use axum::{extract::State, http::StatusCode, Json};
use serde::{Deserialize, Serialize};

use crate::EngineState;
use super::{MetadataUpdateResponse, MetadataUpdateError, update_metadata_and_schema};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextJwtUpdateRequest {
    pub role: String,
    pub replace: bool,
}

pub async fn handle_context_jwt_update(
    State(state): State<EngineState>,
    Json(request): Json<ContextJwtUpdateRequest>,
) -> Result<Json<MetadataUpdateResponse>, (StatusCode, Json<MetadataUpdateError>)> {

    // Apply update
    let role = request.role.clone();
    let replace = request.replace;

    let result = update_metadata_and_schema(&state, move |_metadata| {
        // TODO: Implement metadata mutation logic - set current context role
        tracing::info!("Context JWT update: role={}, replace={}", role, replace);
        Ok(())
    }).await;

    match result {
        Ok(_) => Ok(Json(MetadataUpdateResponse {
            status: "success".to_string(),
            message: "Context JWT updated successfully".to_string(),
            details: Some(serde_json::json!({
                "role": request.role,
                "replace": request.replace,
            })),
        })),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(MetadataUpdateError {
                status: "error".to_string(),
                message: format!("Failed to update context JWT: {}", e),
                errors: vec![],
            })
        )),
    }
}
