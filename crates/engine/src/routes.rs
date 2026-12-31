mod graphql;
mod introspect;
mod introspect_snapshot;
pub mod introspect_native_queries_simple;
mod metadata_update;
pub use graphql::{handle_explain_request, handle_request};
pub use introspect::{handle_introspect_request, generate_complete_metadata};
pub use introspect_native_queries_simple::{handle_introspect_native_queries, patch_metadata_with_native_queries, NativeQueryEntry, NativeQueryColumnInfo};

use axum::{
    Router,
    extract::DefaultBodyLimit,
    response::Html,
    routing::{get, post},
};
use base64::engine::Engine;
use std::hash;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;

use crate::{
    EngineState, StartupError, build_cors_layer, explain_request_tracing_middleware,
    graphql_request_tracing_middleware,
};

use super::types::RequestType;

pub fn get_base_routes(state: EngineState, request_body_limit: usize) -> Router {
    let graphql_route = Router::new()
        .route("/graphql", post(handle_request))
        .layer(axum::middleware::from_fn(|request, next| {
            graphql_request_tracing_middleware(RequestType::Http, request, next)
        }))
        // *PLEASE DO NOT ADD ANY MIDDLEWARE
        // BEFORE THE `graphql_request_tracing_middleware`*
        // Refer to it for more details.
        .layer(TraceLayer::new_for_http())
        .with_state(state.clone());

    let explain_route = Router::new()
        .route("/v1/explain", post(handle_explain_request))
        .layer(axum::middleware::from_fn(
            explain_request_tracing_middleware,
        ))
        // *PLEASE DO NOT ADD ANY MIDDLEWARE
        // BEFORE THE `explain_request_tracing_middleware`*
        // Refer to it for more details.
        .layer(TraceLayer::new_for_http())
        .with_state(state.clone());

    let health_route = Router::new().route("/health", get(handle_health));

    let introspect_route = Router::new()
        .route("/introspect", post(handle_introspect_request))
        .with_state(state.clone());

    let native_queries_route = Router::new()
        .route("/introspect-native-queries", post(handle_introspect_native_queries))
        .with_state(state.clone());

    // NEW: Metadata update routes (feature-flagged)
    let metadata_update_routes = Router::new()
        .route(
            "/CommandPermissions",
            post(metadata_update::handle_command_permissions_update)
        )
        .route(
            "/typePermissions",
            post(metadata_update::handle_type_permissions_update)
        )
        .route(
            "/modelPermissions",
            post(metadata_update::handle_model_permissions_update)
        )
        .route(
            "/context_jwt",
            post(metadata_update::handle_context_jwt_update)
        )
        .route(
            "/permissions",
            post(metadata_update::handle_batch_permissions_update)
        )
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            metadata_update::check_feature_flag
        ))
        .with_state(state.clone());

    // Note: In axum, route registration order doesn't matter. More specific routes are matched first.
    Router::new()
        // serve graphiql at root
        .route("/", get(graphiql))
        // The '/graphql' route
        .merge(graphql_route)
        // The '/v1/explain' route
        .merge(explain_route)
        // The '/health' route
        .merge(health_route)
        // The '/introspect' route
        .merge(introspect_route)
        // The native queries routes
        .merge(native_queries_route)
        // The metadata update routes (feature-flagged)
        .merge(metadata_update_routes)
        // Set request payload limit
        .layer(DefaultBodyLimit::max(request_body_limit))
}

/// Serve the introspection metadata file and its hash at `/metadata` and `/metadata-hash` respectively.
/// This is a temporary workaround to enable the console to interact with an engine process running locally.
pub async fn get_metadata_routes(
    introspection_metadata_path: &PathBuf,
) -> Result<Router, StartupError> {
    let file_contents = tokio::fs::read_to_string(introspection_metadata_path)
        .await
        .map_err(|err| StartupError::ReadSchema(err.into()))?;
    let mut hasher = hash::DefaultHasher::new();
    file_contents.hash(&mut hasher);
    let hash = hasher.finish();
    let base64_hash = base64::engine::general_purpose::STANDARD.encode(hash.to_ne_bytes());
    let metadata_routes = Router::new()
        .route("/metadata", get(|| async { file_contents }))
        .route("/metadata-hash", get(|| async { base64_hash }));
    Ok(metadata_routes)
}


pub fn get_cors_layer(allow_origin: &[String]) -> CorsLayer {
    build_cors_layer(allow_origin)
}

/// Health check endpoint
async fn handle_health() -> reqwest::StatusCode {
    reqwest::StatusCode::OK
}

async fn graphiql() -> Html<&'static str> {
    Html(include_str!("index.html"))
}
