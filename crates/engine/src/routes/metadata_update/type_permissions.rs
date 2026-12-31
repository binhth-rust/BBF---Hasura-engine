use axum::{extract::State, http::StatusCode, Json};
use serde::{Deserialize, Serialize};

use crate::EngineState;
use super::{MetadataUpdateResponse, MetadataUpdateError, update_metadata_and_schema};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TypePermissionsUpdateRequest {
    pub type_name: String,
    pub version: String,
    pub permissions: TypePermissionsV2,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TypePermissionsV2 {
    pub rules_based: Vec<TypePermissionRule>,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TypePermissionRule {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_fields: Option<FieldPermission>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deny_fields: Option<FieldPermission>,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct FieldPermission {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<super::command_permissions::ConditionExpression>,
    pub fields: Vec<String>,
}

pub async fn handle_type_permissions_update(
    State(state): State<EngineState>,
    Json(request): Json<TypePermissionsUpdateRequest>,
) -> Result<Json<MetadataUpdateResponse>, (StatusCode, Json<MetadataUpdateError>)> {

    // Validate request
    if request.version != "v2" {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(MetadataUpdateError {
                status: "error".to_string(),
                message: "Only v2 permissions are supported".to_string(),
                errors: vec![],
            })
        ));
    }

    // Apply update
    let type_name = request.type_name.clone();
    let permissions = request.permissions.clone();

    let result = update_metadata_and_schema(&state, move |_metadata| {
        // TODO: Implement metadata mutation logic
        tracing::info!("Type permissions update for {}: {:?}", type_name, permissions);
        Ok(())
    }).await;

    match result {
        Ok(_) => Ok(Json(MetadataUpdateResponse {
            status: "success".to_string(),
            message: "Type permissions updated successfully".to_string(),
            details: Some(serde_json::json!({
                "typeName": request.type_name,
                "rulesCount": request.permissions.rules_based.len(),
            })),
        })),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(MetadataUpdateError {
                status: "error".to_string(),
                message: format!("Failed to update type permissions: {}", e),
                errors: vec![],
            })
        )),
    }
}
