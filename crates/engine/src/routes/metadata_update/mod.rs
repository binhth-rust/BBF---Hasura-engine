use axum::{
    extract::State,
    http::StatusCode,
    Json,
    response::IntoResponse,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::EngineState;

mod command_permissions;
mod type_permissions;
mod context_jwt;
mod batch_permissions;
mod model_permissions;

pub use command_permissions::handle_command_permissions_update;
pub use type_permissions::handle_type_permissions_update;
pub use context_jwt::handle_context_jwt_update;
pub use batch_permissions::handle_batch_permissions_update;
pub use model_permissions::handle_model_permissions_update;

/// Generic metadata update response
#[derive(Serialize)]
pub struct MetadataUpdateResponse {
    pub status: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
}

/// Generic error response
#[derive(Serialize)]
pub struct MetadataUpdateError {
    pub status: String,
    pub message: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<ValidationError>,
}

#[derive(Serialize)]
pub struct ValidationError {
    pub path: String,
    pub error: String,
}

/// Core metadata update function - applies changes and rebuilds schema
pub async fn update_metadata_and_schema(
    state: &EngineState,
    update_fn: impl FnOnce(&mut open_dds::Metadata) -> Result<(), anyhow::Error>,
) -> Result<(), anyhow::Error> {
    // 1. Acquire write lock on raw metadata
    let mut raw_metadata_guard = state.raw_metadata.write().await;

    // 2. Clone and apply update
    let mut updated_metadata = raw_metadata_guard.clone();
    update_fn(&mut updated_metadata)?;

    // 3. Re-resolve the updated metadata
    let metadata_resolve_config = metadata_resolve::configuration::Configuration::default();

    let (new_resolved_metadata, warnings) =
        metadata_resolve::resolve(updated_metadata.clone(), &metadata_resolve_config)
            .map_err(|e| anyhow::anyhow!("Metadata resolution failed: {:?}", e))?;

    for warning in warnings {
        tracing::warn!("Metadata update warning: {}", warning);
    }

    // 4. Rebuild GraphQL schema
    let new_resolved_metadata_arc = Arc::new(new_resolved_metadata);
    let new_schema = graphql_schema::GDS {
        metadata: new_resolved_metadata_arc.clone(),
    }
    .build_schema()
    .map_err(|e| anyhow::anyhow!("Schema build failed: {:?}", e))?;

    // 5. Atomically commit all updates
    *raw_metadata_guard = updated_metadata;
    drop(raw_metadata_guard);

    let mut resolved_metadata_guard = state.resolved_metadata.write().await;
    *resolved_metadata_guard = new_resolved_metadata_arc;
    drop(resolved_metadata_guard);

    let mut graphql_state_guard = state.graphql_state.write().await;
    *graphql_state_guard = Arc::new(new_schema);
    drop(graphql_state_guard);

    // 6. Clear parse cache (queries may have different authorization now)
    let _ = state.parse_cache.clear();

    tracing::info!("✓ Metadata and GraphQL schema hot-reloaded successfully");

    Ok(())
}

/// Middleware to check if metadata update APIs are enabled
pub async fn check_feature_flag(
    State(state): State<EngineState>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> impl IntoResponse {
    if !state.feature_flags.metadata_update_apis {
        return (
            StatusCode::NOT_FOUND,
            Json(MetadataUpdateError {
                status: "error".to_string(),
                message: "Metadata update APIs are disabled. Set ENABLE_METADATA_UPDATE_APIS=true to enable.".to_string(),
                errors: vec![],
            })
        ).into_response();
    }

    next.run(request).await
}
