use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;

use crate::connector::{ConnectorType, DataConnector};
use crate::error::ConnectorError;
use crate::postgres::PostgresConnector;

/// Global connection pool manager
pub struct ConnectorPoolManager {
    connectors: RwLock<HashMap<String, Arc<dyn DataConnector>>>,
}

impl ConnectorPoolManager {
    pub fn new() -> Self {
        tracing::info!("Creating new ConnectorPoolManager");
        Self {
            connectors: RwLock::new(HashMap::new()),
        }
    }

    /// Register a new connector
    pub async fn register_connector(
        &self,
        name: String,
        connector: Arc<dyn DataConnector>,
    ) -> Result<(), ConnectorError> {
        tracing::info!("Registering connector: {}", name);
        let mut connectors = self.connectors.write().await;
        connectors.insert(name, connector);
        Ok(())
    }

    /// Get connector by name
    pub async fn get_connector(
        &self,
        name: &str,
    ) -> Result<Arc<dyn DataConnector>, ConnectorError> {
        let connectors = self.connectors.read().await;
        connectors
            .get(name)
            .cloned()
            .ok_or_else(|| ConnectorError::ConnectorNotFound(name.to_string()))
    }

    /// Initialize connector from config with shared pool (recommended)
    pub async fn init_from_config_with_pool(
        &self,
        config: ConnectorConfig,
        shared_pool: sqlx::PgPool,
    ) -> Result<(), ConnectorError> {
        tracing::info!(
            "Initializing connector '{}' with SHARED pool",
            config.name
        );

        match config.connector_type {
            ConnectorType::Postgres => {
                let connector = PostgresConnector::new_with_pool(
                    shared_pool,
                    &config.database_url,
                    config.configuration
                ).await?;

                // Health check
                connector.health_check().await?;
                tracing::info!("PostgreSQL connector health check passed [SHARED POOL]");

                self.register_connector(config.name.clone(), Arc::new(connector))
                    .await?;

                tracing::info!("PostgreSQL connector '{}' initialized with SHARED pool", config.name);
            }
            ConnectorType::Mssql => {
                return Err(ConnectorError::UnsupportedConnector(
                    "MSSQL connector not yet implemented".to_string(),
                ));
            }
        }
        Ok(())
    }

    /// Initialize connector from config (creates its own pool - not recommended)
    pub async fn init_from_config(&self, config: ConnectorConfig) -> Result<(), ConnectorError> {
        tracing::warn!(
            "Initializing connector '{}' with SEPARATE pool (not shared)",
            config.name
        );

        match config.connector_type {
            ConnectorType::Postgres => {
                let connector =
                    PostgresConnector::new(&config.database_url, config.configuration).await?;

                // Health check
                connector.health_check().await?;
                tracing::info!("PostgreSQL connector health check passed");

                self.register_connector(config.name.clone(), Arc::new(connector))
                    .await?;

                tracing::info!("PostgreSQL connector '{}' initialized successfully", config.name);
            }
            ConnectorType::Mssql => {
                return Err(ConnectorError::UnsupportedConnector(
                    "MSSQL connector not yet implemented".to_string(),
                ));
            }
        }
        Ok(())
    }

    /// Reload connector with new configuration
    pub async fn reload_connector(&self, config: ConnectorConfig) -> Result<(), ConnectorError> {
        tracing::info!(
            "Reloading connector '{}' with new configuration",
            config.name
        );

        match config.connector_type {
            ConnectorType::Postgres => {
                let connector =
                    PostgresConnector::new(&config.database_url, config.configuration).await?;

                // Health check
                connector.health_check().await?;
                tracing::info!("PostgreSQL connector health check passed after reload");

                // Replace existing connector
                let mut connectors = self.connectors.write().await;
                connectors.insert(config.name.clone(), Arc::new(connector));

                tracing::info!("PostgreSQL connector '{}' reloaded successfully", config.name);
            }
            ConnectorType::Mssql => {
                return Err(ConnectorError::UnsupportedConnector(
                    "MSSQL connector not yet implemented".to_string(),
                ));
            }
        }
        Ok(())
    }

    /// List all registered connectors
    pub async fn list_connectors(&self) -> Vec<String> {
        let connectors = self.connectors.read().await;
        connectors.keys().cloned().collect()
    }

    /// Check health of all connectors
    pub async fn health_check_all(&self) -> HashMap<String, Result<(), ConnectorError>> {
        let connectors = self.connectors.read().await;
        let mut results = HashMap::new();

        for (name, connector) in connectors.iter() {
            let result = connector.health_check().await;
            results.insert(name.clone(), result);
        }

        results
    }
}

impl Default for ConnectorPoolManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Connector configuration
#[derive(Debug)]
pub struct ConnectorConfig {
    pub name: String,
    pub connector_type: ConnectorType,
    pub database_url: String,
    pub configuration: ndc_postgres_configuration::Configuration,
}
