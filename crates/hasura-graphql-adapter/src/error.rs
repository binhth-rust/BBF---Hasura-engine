use thiserror::Error;

#[derive(Debug, Error)]
pub enum GraphQLError {
    #[error("Initialization failed: {0}")]
    Initialization(String),

    #[error("Query execution failed: {0}")]
    Execution(String),

    #[error("Serialization failed: {0}")]
    Serialization(String),

    #[error("Invalid GraphQL: {0}")]
    InvalidQuery(String),
}
