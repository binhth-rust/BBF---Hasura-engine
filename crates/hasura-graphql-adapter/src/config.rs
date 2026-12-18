/// Configuration for the GraphQL adapter
#[derive(Clone)]
pub struct AdapterConfig {
    /// PostgreSQL database URL
    pub database_url: String,

    /// Path to OpenDDS metadata directory
    pub metadata_path: std::path::PathBuf,

    /// Expose internal errors in responses
    pub expose_internal_errors: bool,

    /// Shared connection pool from BBF engine (optional)
    pub shared_pool: Option<sqlx::PgPool>,
}

impl std::fmt::Debug for AdapterConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AdapterConfig")
            .field("database_url", &"<redacted>")
            .field("metadata_path", &self.metadata_path)
            .field("expose_internal_errors", &self.expose_internal_errors)
            .field("shared_pool", &self.shared_pool.as_ref().map(|_| "<pool>"))
            .finish()
    }
}

impl AdapterConfig {
    pub fn new(database_url: impl Into<String>, metadata_path: impl Into<std::path::PathBuf>) -> Self {
        Self {
            database_url: database_url.into(),
            metadata_path: metadata_path.into(),
            expose_internal_errors: false,
            shared_pool: None,
        }
    }

    pub fn with_expose_errors(mut self, expose: bool) -> Self {
        self.expose_internal_errors = expose;
        self
    }

    pub fn with_shared_pool(mut self, pool: sqlx::PgPool) -> Self {
        self.shared_pool = Some(pool);
        self
    }
}
