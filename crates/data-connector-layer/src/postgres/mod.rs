use async_trait::async_trait;
use ndc_models::{MutationRequest, MutationResponse, QueryRequest, QueryResponse};
use ndc_postgres_configuration::Configuration;
use query_engine_execution;
use query_engine_sql;
use query_engine_translation::translation;
use sqlx::{PgPool, Row, postgres::PgPoolOptions};

use crate::connector::DataConnector;
use crate::error::ConnectorError;

pub struct PostgresConnector {
    pool: PgPool,
    configuration: Configuration,
    metrics: query_engine_execution::metrics::Metrics,
    db_info: query_engine_execution::database_info::DatabaseInfo,
}

impl PostgresConnector {
    /// Create new connector with shared pool (recommended)
    pub async fn new_with_pool(
        pool: PgPool,
        database_url: &str,
        configuration: Configuration,
    ) -> Result<Self, ConnectorError> {
        tracing::info!("Initializing PostgresConnector with SHARED pool from BBF engine");

        // Initialize metrics
        let mut registry = prometheus::Registry::new();
        let metrics = query_engine_execution::metrics::Metrics::initialize(&mut registry)
            .map_err(|e| ConnectorError::InitError(format!("Failed to initialize metrics: {}", e)))?;

        tracing::info!("Metrics initialized");

        // Get database info
        let db_info = Self::fetch_database_info(&pool, database_url).await?;

        tracing::info!(
            "Database info: {} {:?} on {:?}:{:?} [SHARED POOL]",
            db_info.system_name,
            db_info.system_version.string,
            db_info.server_host,
            db_info.server_port
        );

        Ok(Self {
            pool,
            configuration,
            metrics,
            db_info,
        })
    }

    /// Create new connector with its own pool (legacy, not recommended)
    pub async fn new(
        database_url: &str,
        configuration: Configuration,
    ) -> Result<Self, ConnectorError> {
        tracing::warn!("Creating PostgresConnector with SEPARATE pool (not shared with BBF)");
        tracing::info!("Initializing PostgresConnector with URL: {}", Self::mask_password(database_url));

        // Read pool config from env vars with defaults
        let max_connections = std::env::var("DB_POOL_MAX_CONNECTIONS")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(50);

        let min_connections = std::env::var("DB_POOL_MIN_CONNECTIONS")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(5);

        // 1. Create connection pool with aggressive cleanup
        let pool = PgPoolOptions::new()
            .max_connections(max_connections)
            .min_connections(min_connections)
            .acquire_timeout(std::time::Duration::from_secs(30))
            .idle_timeout(Some(std::time::Duration::from_secs(5)))  // Close idle after 5s
            .max_lifetime(Some(std::time::Duration::from_secs(60)))  // Recycle after 1 min
            .test_before_acquire(false)  // Skip health check on acquire for speed
            .connect(database_url)
            .await
            .map_err(|e| ConnectorError::ConnectionError(format!("Failed to connect to PostgreSQL: {}", e)))?;

        tracing::info!(
            max_connections = max_connections,
            min_connections = min_connections,
            "PostgreSQL pool created with prepared statements enabled"
        );

        // 2. Initialize metrics
        let mut registry = prometheus::Registry::new();
        let metrics = query_engine_execution::metrics::Metrics::initialize(&mut registry)
            .map_err(|e| ConnectorError::InitError(format!("Failed to initialize metrics: {}", e)))?;

        tracing::info!("Metrics initialized");

        // 3. Get database info
        let db_info = Self::fetch_database_info(&pool, database_url).await?;

        tracing::info!(
            "Database info: {} {:?} on {:?}:{:?}",
            db_info.system_name,
            db_info.system_version.string,
            db_info.server_host,
            db_info.server_port
        );

        Ok(Self {
            pool,
            configuration,
            metrics,
            db_info,
        })
    }

    async fn fetch_database_info(
        pool: &PgPool,
        database_url: &str,
    ) -> Result<query_engine_execution::database_info::DatabaseInfo, ConnectorError> {
        // Query PostgreSQL for version and connection info
        let row = sqlx::query("SELECT version(), current_user, current_database()")
            .fetch_one(pool)
            .await
            .map_err(|e| ConnectorError::DatabaseError(format!("Failed to fetch database info: {}", e)))?;

        let version_string: String = row.get(0);
        let username: String = row.get(1);
        let database: String = row.get(2);

        // Parse connection string for host/port
        let (host, port) = Self::parse_connection_string(database_url);

        Ok(query_engine_execution::database_info::DatabaseInfo {
            system_name: query_engine_execution::database_info::DATABASE_POSTGRESQL,
            system_version: query_engine_execution::database_info::DatabaseVersion {
                string: Some(version_string.clone()),
                number: Some(Self::parse_pg_version(&version_string)),
            },
            server_username: Some(username),
            server_database: Some(database),
            server_host: Some(host),
            server_port: Some(port.parse::<u16>().unwrap_or(5432)),
        })
    }

    fn parse_pg_version(version: &str) -> u32 {
        // Parse "PostgreSQL 14.5 ..." -> 140005
        let parts: Vec<&str> = version.split_whitespace().collect();
        if parts.len() >= 2 {
            let version_parts: Vec<&str> = parts[1].split('.').collect();
            if let (Some(major), Some(minor)) = (
                version_parts.first().and_then(|s| s.parse::<u32>().ok()),
                version_parts.get(1).and_then(|s| s.parse::<u32>().ok()),
            ) {
                return major * 10000 + minor * 100;
            }
        }
        140000 // default to 14.0
    }

    fn parse_connection_string(url: &str) -> (String, String) {
        // Parse postgresql://user:pass@host:port/db
        if let Some(at_pos) = url.rfind('@') {
            if let Some(slash_pos) = url[at_pos..].find('/') {
                let host_port = &url[at_pos + 1..at_pos + slash_pos];
                if let Some(colon_pos) = host_port.find(':') {
                    let host = host_port[..colon_pos].to_string();
                    let port = host_port[colon_pos + 1..].to_string();
                    return (host, port);
                }
                return (host_port.to_string(), "5432".to_string());
            }
        }
        ("localhost".to_string(), "5432".to_string())
    }

    fn mask_password(url: &str) -> String {
        // Mask password in connection string for logging
        if let Some(at_pos) = url.rfind('@') {
            if let Some(colon_pos) = url[..at_pos].rfind(':') {
                if let Some(slash_pos) = url[..colon_pos].rfind('/') {
                    return format!(
                        "{}:****{}",
                        &url[..slash_pos + 1 + colon_pos - slash_pos],
                        &url[at_pos..]
                    );
                }
            }
        }
        url.to_string()
    }

    pub fn get_pool(&self) -> &PgPool {
        &self.pool
    }
}

#[async_trait]
impl DataConnector for PostgresConnector {
    async fn execute_query(
        &self,
        request: &QueryRequest,
    ) -> Result<QueryResponse, ConnectorError> {
        tracing::debug!("Executing query on collection: {:?}", request.collection);

        // Step 1: Translate NDC QueryRequest → SQL ExecutionPlan
        let plan = translation::query::translate(&self.configuration.metadata, request.clone())
            .map_err(|e| {
                tracing::error!("Translation error: {:?}", e);
                // Check if this is a validation error with structured data
                if let Some(validation) = e.validation_details() {
                    ConnectorError::TranslationValidationError {
                        message: e.to_string(),
                        validation: validation.clone(),
                    }
                } else {
                    // Use Display format for cleaner error messages
                    ConnectorError::TranslationError(e.to_string())
                }
            })?;

        tracing::debug!("Query translated successfully");

        // Step 2: Execute plan on database
        let result_bytes = query_engine_execution::query::execute(
            &self.pool,
            &self.db_info,
            &self.metrics,
            plan,
        )
        .await
        .map_err(|e| {
            tracing::error!("Execution error: {}", e);
            ConnectorError::ExecutionError(e.to_string())
        })?;

        tracing::debug!("Query executed, result size: {} bytes", result_bytes.len());

        // Step 3: Parse result bytes → QueryResponse
        let response: QueryResponse = serde_json::from_slice(&result_bytes).map_err(|e| {
            tracing::error!("Response parse error: {}", e);
            ConnectorError::ResponseParseError(e.to_string())
        })?;

        tracing::debug!("Query response parsed successfully");

        Ok(response)
    }

    async fn execute_mutation(
        &self,
        request: &MutationRequest,
    ) -> Result<MutationResponse, ConnectorError> {
        use query_engine_sql::sql::ast::transaction::IsolationLevel;

        tracing::debug!("Executing mutation with {} operations", request.operations.len());

        // DEBUG: Log full mutation request structure
        tracing::debug!("Full mutation request: {}", serde_json::to_string_pretty(request).unwrap_or_else(|_| "Unable to serialize".to_string()));

        // Step 1: Translate each operation
        let mutations = request
            .operations
            .iter()
            .enumerate()
            .map(|(idx, op)| {
                tracing::debug!("Translating operation {}: {:?}", idx, serde_json::to_string_pretty(op).unwrap_or_else(|_| "Unable to serialize".to_string()));
                translation::mutation::translate(
                    &self.configuration.metadata,
                    op.clone(),
                    request.collection_relationships.clone(),
                    self.configuration.mutations_version,
                    self.configuration.mutations_prefix.clone(),
                )
            })
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| {
                tracing::error!("Translation error: {:?}", e);
                // Check if this is a validation error with structured data
                if let Some(validation) = e.validation_details() {
                    ConnectorError::TranslationValidationError {
                        message: e.to_string(),
                        validation: validation.clone(),
                    }
                } else {
                    // Use Display format for cleaner error messages
                    ConnectorError::TranslationError(e.to_string())
                }
            })?;

        tracing::debug!("Mutations translated successfully");

        // Step 2: Create execution plan with transaction
        let plan = query_engine_sql::sql::execution_plan::simple_mutations_execution_plan(
            IsolationLevel::ReadCommitted,
            mutations,
        );

        // Step 3: Execute
        let result_bytes = query_engine_execution::mutation::execute(
            &self.pool,
            &self.db_info,
            &self.metrics,
            plan,
        )
        .await
        .map_err(|e| {
            tracing::error!("Execution error: {}", e);
            ConnectorError::ExecutionError(e.to_string())
        })?;

        tracing::debug!("Mutation executed, result size: {} bytes", result_bytes.len());

        // Step 4: Parse result
        let response: MutationResponse = serde_json::from_slice(&result_bytes).map_err(|e| {
            tracing::error!("Response parse error: {}", e);
            ConnectorError::ResponseParseError(e.to_string())
        })?;

        tracing::debug!("Mutation response parsed successfully");

        Ok(response)
    }

    fn name(&self) -> &str {
        "postgres"
    }

    async fn health_check(&self) -> Result<(), ConnectorError> {
        sqlx::query("SELECT 1")
            .fetch_one(&self.pool)
            .await
            .map_err(|e| ConnectorError::HealthCheckError(e.to_string()))?;
        Ok(())
    }
}
