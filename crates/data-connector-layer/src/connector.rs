use async_trait::async_trait;
use ndc_models::{MutationRequest, MutationResponse, QueryRequest, QueryResponse};

use crate::error::ConnectorError;

/// Trait for all data connectors (Postgres, MSSQL, MySQL, etc.)
#[async_trait]
pub trait DataConnector: Send + Sync {
    /// Execute NDC query request
    async fn execute_query(&self, request: &QueryRequest)
        -> Result<QueryResponse, ConnectorError>;

    /// Execute NDC mutation request
    async fn execute_mutation(
        &self,
        request: &MutationRequest,
    ) -> Result<MutationResponse, ConnectorError>;

    /// Get connector name for tracing
    fn name(&self) -> &str;

    /// Check if connector is healthy
    async fn health_check(&self) -> Result<(), ConnectorError>;
}

/// Connector type enum
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConnectorType {
    Postgres,
    Mssql,
    // Future: Mysql, Sqlite, Clickhouse, etc.
}
