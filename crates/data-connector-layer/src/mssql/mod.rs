// MSSQL connector implementation placeholder
// TODO: Implement when ndc-sqlserver crates are available

use async_trait::async_trait;
use ndc_models::{MutationRequest, MutationResponse, QueryRequest, QueryResponse};

use crate::connector::DataConnector;
use crate::error::ConnectorError;

pub struct MssqlConnector {
    // TODO: Add MSSQL-specific fields
}

impl MssqlConnector {
    pub async fn new(_database_url: &str) -> Result<Self, ConnectorError> {
        Err(ConnectorError::UnsupportedConnector(
            "MSSQL connector not yet implemented".to_string(),
        ))
    }
}

#[async_trait]
impl DataConnector for MssqlConnector {
    async fn execute_query(
        &self,
        _request: &QueryRequest,
    ) -> Result<QueryResponse, ConnectorError> {
        Err(ConnectorError::UnsupportedConnector(
            "MSSQL connector not yet implemented".to_string(),
        ))
    }

    async fn execute_mutation(
        &self,
        _request: &MutationRequest,
    ) -> Result<MutationResponse, ConnectorError> {
        Err(ConnectorError::UnsupportedConnector(
            "MSSQL connector not yet implemented".to_string(),
        ))
    }

    fn name(&self) -> &str {
        "mssql"
    }

    async fn health_check(&self) -> Result<(), ConnectorError> {
        Err(ConnectorError::UnsupportedConnector(
            "MSSQL connector not yet implemented".to_string(),
        ))
    }
}
