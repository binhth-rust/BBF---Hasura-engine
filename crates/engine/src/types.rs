use std::sync::Arc;
use tokio::sync::RwLock;

use engine_types::{ExposeInternalErrors, HttpContext};
use graphql_schema::GDS;
use lang_graphql as gql;
use tracing_util::{ErrorVisibility, TraceableError};

use crate::feature_flags::FeatureFlags;
use crate::metadata_cache::MetadataCache;
use crate::routes::NativeQueryEntry;

#[derive(Clone)] // Cheap to clone as heavy fields are wrapped in `Arc`
pub struct EngineState {
    pub expose_internal_errors: ExposeInternalErrors,
    pub http_context: HttpContext,
    // Wrapped in RwLock for hot reloading
    pub graphql_state: Arc<RwLock<Arc<gql::schema::Schema<GDS>>>>,
    pub resolved_metadata: Arc<RwLock<Arc<metadata_resolve::Metadata>>>,
    // Raw OpenDD metadata for hot-reload
    pub raw_metadata: Arc<RwLock<open_dds::Metadata>>,
    // Direct NDC connector pool (optional - for direct mode)
    pub connector_pool: Option<Arc<data_connector_layer::ConnectorPoolManager>>,
    // Metadata cache for introspection results
    pub metadata_cache: Arc<MetadataCache>,
    // GraphQL parse cache - eliminates re-parsing overhead for repeated queries
    // Provides 40-60% latency reduction on cache hits
    pub parse_cache: graphql_frontend::ParseCache,
    // Native queries cache - cached in memory from /introspect-native-queries endpoint
    pub native_queries_cache: Arc<RwLock<Vec<NativeQueryEntry>>>,
    // Feature flags
    pub feature_flags: Arc<FeatureFlags>,
}

#[derive(thiserror::Error, Debug)]
#[allow(clippy::enum_variant_names)]
pub enum StartupError {
    #[error("failed to build engine state - {0}")]
    ReadSchema(anyhow::Error),
}

impl TraceableError for StartupError {
    fn visibility(&self) -> tracing_util::ErrorVisibility {
        ErrorVisibility::User
    }
}

/// The type of request being made to the engine
pub enum RequestType {
    Http,
}

impl RequestType {
    /// Convert the request type to a string
    /// Used to set the attribute on the "/graphql" span
    pub fn to_str(&self) -> &'static str {
        match self {
            RequestType::Http => "http",
        }
    }
}
