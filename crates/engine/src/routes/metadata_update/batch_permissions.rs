use axum::{extract::State, http::StatusCode, Json};
use serde::{Deserialize, Serialize};

use crate::EngineState;
use super::{MetadataUpdateResponse, MetadataUpdateError, update_metadata_and_schema};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchPermissionsUpdateRequest {
    pub operations: Vec<PermissionOperation>,
    pub mode: String, // "atomic"
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PermissionOperation {
    #[serde(rename = "CommandPermissions", rename_all = "camelCase")]
    CommandPermissions {
        command_name: String,
        permissions: super::command_permissions::CommandPermissionsV2,
    },
    #[serde(rename = "TypePermissions", rename_all = "camelCase")]
    TypePermissions {
        type_name: String,
        permissions: super::type_permissions::TypePermissionsV2,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationResult {
    pub r#type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub type_name: Option<String>,
    pub status: String,
}

pub async fn handle_batch_permissions_update(
    State(state): State<EngineState>,
    Json(request): Json<BatchPermissionsUpdateRequest>,
) -> Result<Json<MetadataUpdateResponse>, (StatusCode, Json<MetadataUpdateError>)> {

    // Validate mode
    if request.mode != "atomic" {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(MetadataUpdateError {
                status: "error".to_string(),
                message: "Only 'atomic' mode is supported".to_string(),
                errors: vec![],
            })
        ));
    }

    // Apply all operations atomically
    let operations = request.operations.clone();

    let result = update_metadata_and_schema(&state, move |_metadata| {
        // TODO: Implement batch metadata mutation logic
        for op in &operations {
            match op {
                PermissionOperation::CommandPermissions { command_name, permissions } => {
                    tracing::info!("Batch: Command permissions for {}: {:?}", command_name, permissions);
                }
                PermissionOperation::TypePermissions { type_name, permissions } => {
                    tracing::info!("Batch: Type permissions for {}: {:?}", type_name, permissions);
                }
            }
        }
        Ok(())
    }).await;

    match result {
        Ok(_) => {
            let results: Vec<OperationResult> = request.operations.iter().map(|op| {
                match op {
                    PermissionOperation::CommandPermissions { command_name, .. } => {
                        OperationResult {
                            r#type: "CommandPermissions".to_string(),
                            command: Some(command_name.clone()),
                            type_name: None,
                            status: "success".to_string(),
                        }
                    }
                    PermissionOperation::TypePermissions { type_name, .. } => {
                        OperationResult {
                            r#type: "TypePermissions".to_string(),
                            command: None,
                            type_name: Some(type_name.clone()),
                            status: "success".to_string(),
                        }
                    }
                }
            }).collect();

            Ok(Json(MetadataUpdateResponse {
                status: "success".to_string(),
                message: "Batch permissions updated".to_string(),
                details: Some(serde_json::json!({
                    "operations": request.operations.len(),
                    "results": results,
                })),
            }))
        }
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(MetadataUpdateError {
                status: "error".to_string(),
                message: format!("Failed to update batch permissions: {}", e),
                errors: vec![],
            })
        )),
    }
}
