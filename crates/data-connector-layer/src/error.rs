use thiserror::Error;
use std::collections::HashMap;

#[derive(Error, Debug)]
pub enum ConnectorError {
    #[error("Connection error: {0}")]
    ConnectionError(String),

    #[error("Configuration error: {0}")]
    ConfigError(String),

    #[error("Initialization error: {0}")]
    InitError(String),

    #[error("Translation error: {0}")]
    TranslationError(String),

    #[error("Translation validation error: {message}")]
    TranslationValidationError {
        message: String,
        validation: HashMap<String, String>,
    },

    #[error("Execution error: {0}")]
    ExecutionError(String),

    #[error("Response parse error: {0}")]
    ResponseParseError(String),

    #[error("Database error: {0}")]
    DatabaseError(String),

    #[error("Connector not found: {0}")]
    ConnectorNotFound(String),

    #[error("Unsupported connector: {0}")]
    UnsupportedConnector(String),

    #[error("Health check failed: {0}")]
    HealthCheckError(String),

    #[error("Serialization error: {0}")]
    SerializationError(String),
}

impl ConnectorError {
    /// Extract validation details if this is a validation error
    pub fn validation_details(&self) -> Option<&HashMap<String, String>> {
        match self {
            ConnectorError::TranslationValidationError { validation, .. } => Some(validation),
            _ => None,
        }
    }
}
