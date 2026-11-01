/// Configuration for the GraphQL adapter
#[derive(Debug, Clone)]
pub struct AdapterConfig {
    /// PostgreSQL database URL
    pub database_url: String,

    /// Path to OpenDDS metadata directory
    pub metadata_path: std::path::PathBuf,

    /// Expose internal errors in responses
    pub expose_internal_errors: bool,
}

impl AdapterConfig {
    pub fn new(database_url: impl Into<String>, metadata_path: impl Into<std::path::PathBuf>) -> Self {
        Self {
            database_url: database_url.into(),
            metadata_path: metadata_path.into(),
            expose_internal_errors: false,
        }
    }

    pub fn with_expose_errors(mut self, expose: bool) -> Self {
        self.expose_internal_errors = expose;
        self
    }
}
