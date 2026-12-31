use axum::{extract::State, http::StatusCode, Json};
use serde::{Deserialize, Serialize};

use crate::EngineState;
use super::{MetadataUpdateResponse, MetadataUpdateError, update_metadata_and_schema};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelPermissionsUpdateRequest {
    pub model_name: String,
    pub version: String,
    pub permissions: ModelPermissionsV2,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ModelPermissionsV2 {
    pub rules_based: Vec<ModelPermissionRule>,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ModelPermissionRule {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow: Option<AllowRule>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deny: Option<DenyRule>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filter: Option<FilterRule>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset_argument: Option<super::command_permissions::PresetArgumentRule>,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct AllowRule {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<super::command_permissions::ConditionExpression>,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct DenyRule {
    pub condition: super::command_permissions::ConditionExpression,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct FilterRule {
    pub condition: super::command_permissions::ConditionExpression,
    pub predicate: ModelPredicate,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub enum ModelPredicate {
    And(Vec<ModelPredicate>),
    Or(Vec<ModelPredicate>),
    Not(Box<ModelPredicate>),
    FieldComparison {
        field: String,
        operator: String,
        value: super::command_permissions::ValueExpression,
    },
}

pub async fn handle_model_permissions_update(
    State(state): State<EngineState>,
    Json(request): Json<ModelPermissionsUpdateRequest>,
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
    let model_name = request.model_name.clone();
    let permissions = request.permissions.clone();

    let result = update_metadata_and_schema(&state, move |_metadata| {
        // TODO: Implement metadata mutation logic
        tracing::info!("Model permissions update for {}: {:?}", model_name, permissions);
        Ok(())
    }).await;

    match result {
        Ok(_) => Ok(Json(MetadataUpdateResponse {
            status: "success".to_string(),
            message: "Model permissions updated successfully".to_string(),
            details: Some(serde_json::json!({
                "model": request.model_name,
                "rulesCount": request.permissions.rules_based.len(),
            })),
        })),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(MetadataUpdateError {
                status: "error".to_string(),
                message: format!("Failed to update model permissions: {}", e),
                errors: vec![],
            })
        )),
    }
}
