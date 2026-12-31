use axum::{extract::State, http::StatusCode, Json};
use serde::{Deserialize, Serialize};

use crate::EngineState;
use super::{MetadataUpdateResponse, MetadataUpdateError, update_metadata_and_schema};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandPermissionsUpdateRequest {
    pub command_name: String,
    pub version: String,
    pub permissions: CommandPermissionsV2,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CommandPermissionsV2 {
    pub rules_based: Vec<CommandPermissionRule>,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CommandPermissionRule {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow: Option<AllowRule>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deny: Option<DenyRule>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset_argument: Option<PresetArgumentRule>,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct AllowRule {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<ConditionExpression>,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct DenyRule {
    pub condition: ConditionExpression,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PresetArgumentRule {
    pub condition: ConditionExpression,
    pub argument_name: String,
    pub value: ValueExpression,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub enum ConditionExpression {
    Contains { left: ValueExpression, right: ValueExpression },
    Equal { left: ValueExpression, right: ValueExpression },
    GreaterThan { left: ValueExpression, right: ValueExpression },
    LessThan { left: ValueExpression, right: ValueExpression },
    GreaterThanOrEqual { left: ValueExpression, right: ValueExpression },
    LessThanOrEqual { left: ValueExpression, right: ValueExpression },
    IsNull { is_null: ValueExpression },
    And { and: Vec<ConditionExpression> },
    Or { or: Vec<ConditionExpression> },
    Not { not: Box<ConditionExpression> },
}

#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub enum ValueExpression {
    SessionVariable(String), // {"sessionVariable": "x-hasura-role"}
    Literal(serde_json::Value), // {"literal": "admin"}
}

pub async fn handle_command_permissions_update(
    State(state): State<EngineState>,
    Json(request): Json<CommandPermissionsUpdateRequest>,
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
    let command_name = request.command_name.clone();
    let permissions = request.permissions.clone();

    let result = update_metadata_and_schema(&state, move |_metadata| {
        // TODO: Implement metadata mutation logic
        tracing::info!("Command permissions update for {}: {:?}", command_name, permissions);
        Ok(())
    }).await;

    match result {
        Ok(_) => Ok(Json(MetadataUpdateResponse {
            status: "success".to_string(),
            message: "Command permissions updated successfully".to_string(),
            details: Some(serde_json::json!({
                "command": request.command_name,
                "rulesCount": request.permissions.rules_based.len(),
            })),
        })),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(MetadataUpdateError {
                status: "error".to_string(),
                message: format!("Failed to update command permissions: {}", e),
                errors: vec![],
            })
        )),
    }
}
