//! Simple GraphQL adapter for leptos-ui-main
//!
//! Provides a simplified API compatible with the old graphql_sql_engine interface.

use std::collections::{HashMap, BTreeMap};

use auth_types::{Role, Session};
use engine::{EngineState, build_state_with_direct_ndc, resolve_metadata};
use engine_types::ExposeInternalErrors;
use graphql_frontend::execute_query_with_parse_cache;
use lang_graphql::http::RawRequest;
use lang_graphql::ast::common::Name;
use serde_json::Value;
use tracing::info;

pub use error::GraphQLError;
pub use config::AdapterConfig;

mod config;
mod error;
mod introspect;
// mod to_sql; // TODO: Fix API compatibility with v3

/// Main adapter engine
pub struct GraphQLAdapter {
    state: EngineState,
}

impl GraphQLAdapter {
    /// Create new adapter with PostgreSQL database
    /// Automatically introspects database and builds in-memory metadata
    pub async fn new(config: AdapterConfig) -> Result<Self, GraphQLError> {
        info!("🚀 Initializing Hasura GraphQL adapter...");

        // Create temp directory for NDC configuration
        let temp_dir = std::env::temp_dir().join("hasura_ndc_config");
        tokio::fs::create_dir_all(&temp_dir)
            .await
            .map_err(|e| GraphQLError::Initialization(format!("Failed to create temp dir: {}", e)))?;

        info!("📁 Using temp config directory: {}", temp_dir.display());

        // Step 1: Introspect database and generate configuration
        info!("🔍 Step 1: Introspecting database...");
        let (introspected_config, tables_count) = introspect::introspect_database(
            &config.database_url,
            &temp_dir,
        )
        .await
        .map_err(|e| GraphQLError::Initialization(format!("Introspection failed: {}", e)))?;

        info!("✅ Found {} tables", tables_count);

        // Step 2: Generate OpenDD metadata using proven function from engine
        info!("🔧 Step 2: Generating OpenDD metadata in memory...");
        let metadata_json = engine::routes::generate_complete_metadata(
            &introspected_config,
            temp_dir.to_str().unwrap(),
            &[], // include all tables
            &config.database_url,
        )
        .await
        .map_err(|e| GraphQLError::Initialization(format!("Metadata generation failed: {}", e)))?;

        // Step 3: Resolve metadata
        info!("📋 Step 3: Resolving metadata...");
        let metadata_config = metadata_resolve::configuration::Configuration::default();
        let resolved_metadata = resolve_metadata(&metadata_json, &metadata_config)
            .map_err(|e| GraphQLError::Initialization(format!("Failed to resolve metadata: {}", e)))?;

        info!("✅ Metadata resolved successfully");

        // Step 4: Set environment variables for build_state_with_direct_ndc
        unsafe {
            std::env::set_var("POSTGRES_DATABASE_URL", &config.database_url);
            std::env::set_var("POSTGRES_METADATA_PATH", temp_dir.to_string_lossy().as_ref());
        }

        // Step 5: Build EngineState with direct NDC mode
        info!("🔨 Step 4: Building engine state with direct NDC mode...");
        let expose_errors = if config.expose_internal_errors {
            ExposeInternalErrors::Expose
        } else {
            ExposeInternalErrors::Censor
        };

        let state = build_state_with_direct_ndc(
            expose_errors,
            resolved_metadata,
            10_000_000, // 10MB response size limit
            true,       // enable_direct_mode
        )
        .await
        .map_err(|e| GraphQLError::Initialization(format!("Failed to build state: {}", e)))?;

        info!("✅ GraphQL adapter initialized successfully with {} tables", tables_count);

        Ok(Self { state })
    }

    /// Execute GraphQL query string with variables
    ///
    /// Compatible interface with graphql_sql_engine::Engine::execute_graphql_with_vars
    pub async fn execute_graphql(
        &self,
        query: &str,
        variables: HashMap<String, Value>,
    ) -> Result<Value, GraphQLError> {
        self.execute_graphql_with_session(query, variables, None).await
    }

    /// Execute with optional session/role
    pub async fn execute_graphql_with_session(
        &self,
        query: &str,
        variables: HashMap<String, Value>,
        role: Option<&str>,
    ) -> Result<Value, GraphQLError> {
        // Create session
        let session = role
            .map(|r| Session::admin(Role::new(r)))
            .unwrap_or_else(|| Session::admin(Role::new("admin")));

        // Convert HashMap<String, Value> to BTreeMap<Name, Value>
        let converted_variables: BTreeMap<Name, Value> = variables
            .into_iter()
            .filter_map(|(k, v)| {
                Name::new(&k).ok().map(|name| (name, v))
            })
            .collect();

        // Build RawRequest
        let request = RawRequest {
            operation_name: None,
            query: query.to_string(),
            variables: if converted_variables.is_empty() {
                None
            } else {
                Some(converted_variables)
            },
        };

        // Read current state
        let graphql_state = self.state.graphql_state.read().await.clone();
        let resolved_metadata = self.state.resolved_metadata.read().await.clone();

        // Execute query
        let headers = axum::http::HeaderMap::new();
        let (_operation_type, response) = execute_query_with_parse_cache(
            &self.state.parse_cache,
            self.state.expose_internal_errors,
            &self.state.http_context,
            &*graphql_state,
            &resolved_metadata,
            &session,
            &headers,
            request,
            None,
        )
        .await;

        // Convert response to JSON
        let response_json = serde_json::to_value(&response.inner())
            .map_err(|e| GraphQLError::Serialization(e.to_string()))?;

        Ok(response_json)
    }

    /// Explain GraphQL query (return execution plan as JSON)
    pub async fn explain_graphql(
        &self,
        query: &str,
        variables: HashMap<String, Value>,
    ) -> Result<Value, GraphQLError> {
        use graphql_frontend::execute_explain;

        let session = Session::admin(Role::new("admin"));

        // Convert variables
        let converted_variables: BTreeMap<Name, Value> = variables
            .into_iter()
            .filter_map(|(k, v)| Name::new(&k).ok().map(|name| (name, v)))
            .collect();

        let request = RawRequest {
            operation_name: None,
            query: query.to_string(),
            variables: if converted_variables.is_empty() {
                None
            } else {
                Some(converted_variables)
            },
        };

        let graphql_state = self.state.graphql_state.read().await.clone();
        let resolved_metadata = self.state.resolved_metadata.read().await.clone();
        let headers = axum::http::HeaderMap::new();

        let (_operation_type, explain_response) = execute_explain(
            self.state.expose_internal_errors,
            &self.state.http_context,
            &*graphql_state,
            &resolved_metadata,
            &session,
            &headers,
            request,
        )
        .await;

        let explain_json = serde_json::to_value(&explain_response)
            .map_err(|e| GraphQLError::Serialization(e.to_string()))?;

        Ok(explain_json)
    }
}
