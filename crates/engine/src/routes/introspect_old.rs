use axum::{extract::State, http::StatusCode, response::IntoResponse, Json};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::EngineState;

#[derive(Debug, Deserialize)]
pub struct IntrospectRequest {
    /// PostgreSQL connection URI
    pub connection_uri: String,
    /// Output directory for configuration.json (optional, defaults to ./static/postgres)
    pub output_dir: Option<String>,
    /// Schemas to exclude from introspection
    #[serde(default)]
    pub excluded_schemas: Vec<String>,
    /// Schemas to include without qualification
    #[serde(default)]
    pub unqualified_schemas: Vec<String>,
    /// Generate OpenDD metadata file (default: true)
    #[serde(default = "default_true")]
    pub generate_metadata: bool,
    /// Tables to include in metadata (empty = all tables)
    #[serde(default)]
    pub include_tables: Vec<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Serialize)]
pub struct IntrospectResponse {
    pub success: bool,
    pub message: String,
    pub configuration_path: Option<String>,
    pub metadata_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tables_count: Option<usize>,
}

/// POST /introspect - Introspect database and generate configuration.json + OpenDD metadata
pub async fn handle_introspect_request(
    State(_state): State<EngineState>,
    Json(request): Json<IntrospectRequest>,
) -> impl IntoResponse {
    tracing::info!(
        "Received introspection request for connection: {}",
        mask_connection_uri(&request.connection_uri)
    );

    match introspect_database(request).await {
        Ok((config_path, metadata_path, tables_count)) => {
            let response = IntrospectResponse {
                success: true,
                message: "Database introspection completed successfully".to_string(),
                configuration_path: Some(config_path.clone()),
                metadata_path,
                error: None,
                tables_count: Some(tables_count),
            };
            tracing::info!("Introspection successful, configuration: {}", config_path);
            (StatusCode::OK, Json(response))
        }
        Err(e) => {
            let error_msg = format!("{:?}", e);
            tracing::error!("Introspection failed: {}", error_msg);
            let response = IntrospectResponse {
                success: false,
                message: "Database introspection failed".to_string(),
                configuration_path: None,
                metadata_path: None,
                error: Some(error_msg),
                tables_count: None,
            };
            (StatusCode::INTERNAL_SERVER_ERROR, Json(response))
        }
    }
}

async fn introspect_database(
    request: IntrospectRequest,
) -> anyhow::Result<(String, Option<String>, usize)> {
    use ndc_postgres_configuration::{
        environment::ProcessEnvironment, introspect, write_parsed_configuration, ParsedConfiguration,
    };

    // Set output directory
    let output_dir = request
        .output_dir
        .unwrap_or_else(|| "./static/postgres".to_string());
    let output_path = PathBuf::from(&output_dir);

    // Create output directory if it doesn't exist
    tokio::fs::create_dir_all(&output_path).await?;

    tracing::debug!("Output directory: {:?}", output_path);

    // Set connection URI in environment for introspection
    unsafe {
        std::env::set_var("CONNECTION_URI", &request.connection_uri);
    }

    // Create initial configuration with v4 format
    let initial_config = ndc_postgres_configuration::version4::ParsedConfiguration {
        version: ndc_postgres_configuration::version4::Version::This,
        schema: Some("https://hasura.io/jsonschemas/ndc-postgres/v4/configuration.json".to_string()),
        connection_settings:
            ndc_postgres_configuration::version4::connection_settings::DatabaseConnectionSettings {
                connection_uri: ndc_postgres_configuration::ConnectionUri(
                    ndc_postgres_configuration::Secret::FromEnvironment {
                        variable: "CONNECTION_URI".into(),
                    },
                ),
                pool_settings: ndc_postgres_configuration::PoolSettings::default(),
                isolation_level: ndc_postgres_configuration::IsolationLevel::default(),
            },
        metadata: ndc_postgres_configuration::version4::metadata::Metadata::default(),
        introspection_options: ndc_postgres_configuration::version4::options::IntrospectionOptions::default(),
        mutations_version: None,
    };

    tracing::info!("Starting database introspection...");

    // Introspect the database
    let environment = ProcessEnvironment {};
    let parsed_config = ParsedConfiguration::Version4(initial_config);
    let introspected_config = introspect(parsed_config, environment).await?;

    tracing::info!("Introspection completed, writing configuration...");

    // Count tables
    let tables_count = match &introspected_config {
        ParsedConfiguration::Version4(config) => config.metadata.tables.0.len(),
        _ => 0,
    };

    // Write configuration to file
    write_parsed_configuration(introspected_config.clone(), &output_path).await?;

    let config_file = output_path.join("configuration.json");
    let config_path = config_file.to_string_lossy().to_string();

    // Generate OpenDD metadata if requested
    let metadata_path = if request.generate_metadata {
        tracing::info!("Generating OpenDD metadata...");
        match generate_opendd_metadata(
            &introspected_config,
            &output_dir,
            &request.include_tables,
        )
        .await
        {
            Ok(path) => Some(path),
            Err(e) => {
                tracing::warn!("Failed to generate OpenDD metadata: {:?}", e);
                None
            }
        }
    } else {
        None
    };

    Ok((config_path, metadata_path, tables_count))
}

async fn generate_opendd_metadata(
    config: &ndc_postgres_configuration::ParsedConfiguration,
    output_dir: &str,
    include_tables: &[String],
) -> anyhow::Result<String> {
    use serde_json::json;
    use std::collections::HashSet;

    // Get the full configuration to generate NDC schema
    let full_config = match config {
        ndc_postgres_configuration::ParsedConfiguration::Version4(c) => c,
        _ => anyhow::bail!("Only Version4 configuration is supported"),
    };

    // Get actual schema from ndc-postgres connector
    tracing::info!("Fetching schema from ndc-postgres connector...");
    let schema_response = ndc_postgres::get_schema(config.clone()).await
        .map_err(|e| anyhow::anyhow!("Failed to get schema from connector: {:?}", e))?;

    tracing::info!("Schema fetched successfully with {} scalar types, {} object types, {} collections",
        schema_response.scalar_types.len(),
        schema_response.object_types.len(),
        schema_response.collections.len()
    );

    // Extract tables for filtering
    let all_tables = &full_config.metadata.tables.0;

    // Filter tables based on include_tables list or max_tables limit
    // Process ALL tables by default, or only specified tables if include_tables is provided
    let tables_to_process: Vec<_> = if !include_tables.is_empty() {
        all_tables
            .iter()
            .filter(|(name, _)| include_tables.contains(&name.as_str().to_string()))
            .collect()
    } else {
        // ✅ Take ALL tables - no limit
        all_tables.iter().collect()
    };

    tracing::info!(
        "Generating metadata for {} tables (out of {} total)",
        tables_to_process.len(),
        all_tables.len()
    );

    // Collect all scalar types used in tables
    let mut used_scalar_types = HashSet::new();
    for (_, table_info) in tables_to_process.iter() {
        for (_, col_info) in &table_info.columns {
            if let ndc_postgres_configuration::version4::metadata::Type::ScalarType(scalar) =
                &col_info.r#type
            {
                used_scalar_types.insert(scalar.as_str().to_string());
            }
        }
    }

    tracing::info!("Found {} unique scalar types in use", used_scalar_types.len());

    // Build NDC scalar types map for DataConnectorLink schema
    let mut ndc_scalar_types = serde_json::Map::new();
    for scalar_type in &used_scalar_types {
        let representation = match scalar_type.as_str() {
            "int2" | "int4" => json!({"type": "int32"}),
            "int8" => json!({"type": "int64"}),
            "varchar" | "text" | "char" | "bpchar" | "uuid" => json!({"type": "string"}),
            "bool" => json!({"type": "boolean"}),
            "float4" => json!({"type": "float32"}),
            "float8" | "numeric" => json!({"type": "float64"}),
            "timestamptz" | "timestamp" | "date" | "time" | "timetz" | "jsonb" | "json" => json!({"type": "string"}),
            _ => json!({"type": "string"}),
        };

        let scalar_def = json!({
            "representation": representation,
            "aggregate_functions": {},
            "comparison_operators": {}
        });
        ndc_scalar_types.insert(scalar_type.clone(), scalar_def);
    }

    // Build NDC object types and collections for DataConnectorLink schema
    let mut ndc_object_types = serde_json::Map::new();
    let mut ndc_collections = Vec::new();

    for (table_name, table_info) in tables_to_process.iter() {
        let table_name_str = table_name.as_str();

        // Build fields for NDC object type
        let mut ndc_fields = serde_json::Map::new();
        for (col_name, col_info) in &table_info.columns {
            let col_name_str = col_name.as_str();

            let field_type = match &col_info.r#type {
                ndc_postgres_configuration::version4::metadata::Type::ScalarType(scalar) => {
                    match col_info.nullable {
                        ndc_postgres_configuration::version4::metadata::Nullable::NonNullable => {
                            json!({
                                "type": "named",
                                "name": scalar.as_str()
                            })
                        }
                        ndc_postgres_configuration::version4::metadata::Nullable::Nullable => {
                            json!({
                                "type": "nullable",
                                "underlying_type": {
                                    "type": "named",
                                    "name": scalar.as_str()
                                }
                            })
                        }
                    }
                }
                _ => json!({
                    "type": "named",
                    "name": "text"
                }),
            };

            ndc_fields.insert(
                col_name_str.to_string(),
                json!({
                    "type": field_type
                }),
            );
        }

        // Add to NDC object_types
        ndc_object_types.insert(
            table_name_str.to_string(),
            json!({
                "fields": ndc_fields
            }),
        );

        // Add to NDC collections
        ndc_collections.push(json!({
            "name": table_name_str,
            "arguments": {},
            "type": table_name_str,
            "uniqueness_constraints": {},
            "foreign_keys": {}
        }));
    }

    // Build v2 metadata structure - NO DataConnectorLink for pure direct mode
    let mut objects = Vec::new();

    // For direct NDC mode, we DON'T include DataConnectorLink in metadata
    // Engine will use connector_pool directly based on CONNECTION_URI env var
    // This bypasses all schema validation issues

    // 1. Add ScalarTypes for each used type
    for scalar_type in &used_scalar_types {
        objects.push(json!({
            "kind": "ScalarType",
            "version": "v1",
            "definition": {
                "name": scalar_type,
                "graphql": {
                    "typeName": scalar_type
                }
            }
        }));

        // Add DataConnectorScalarRepresentation
        let representation = match scalar_type.as_str() {
            "int2" | "int4" | "int8" => scalar_type,
            "varchar" | "text" | "char" | "bpchar" => "String",
            "bool" => "Boolean",
            "float4" | "float8" | "numeric" => "Float",
            "timestamptz" | "timestamp" | "date" | "time" | "timetz" => "String",
            "uuid" => "String",
            _ => "String",
        };

        objects.push(json!({
            "kind": "DataConnectorScalarRepresentation",
            "version": "v1",
            "definition": {
                "dataConnectorName": "postgres",
                "dataConnectorScalarType": scalar_type,
                "representation": representation,
                "graphql": {
                    "comparisonExpressionTypeName": format!("{}ComparisonExp", scalar_type)
                }
            }
        }));
    }

    // 3. For each table, create ObjectType + BooleanExpressionType + Model
    for (table_name, table_info) in tables_to_process.iter() {
        let table_name_str = table_name.as_str();
        let type_name = to_pascal_case(table_name_str);

        // Build fields array for ObjectType
        let mut fields = Vec::new();
        for (col_name, col_info) in &table_info.columns {
            let col_name_str = col_name.as_str();
            let nullable = match col_info.nullable {
                ndc_postgres_configuration::version4::metadata::Nullable::NonNullable => "!",
                ndc_postgres_configuration::version4::metadata::Nullable::Nullable => "",
            };

            let field_type = match &col_info.r#type {
                ndc_postgres_configuration::version4::metadata::Type::ScalarType(scalar) => {
                    format!("{}{}", scalar.as_str(), nullable)
                }
                ndc_postgres_configuration::version4::metadata::Type::ArrayType(_) => {
                    format!("String{}", nullable)
                }
                ndc_postgres_configuration::version4::metadata::Type::CompositeType(_) => {
                    format!("String{}", nullable)
                }
            };

            fields.push(json!({
                "name": col_name_str,
                "type": field_type
            }));
        }

        // Build field mapping for dataConnectorTypeMapping
        let mut field_mapping = serde_json::Map::new();
        for (col_name, _) in &table_info.columns {
            let col_name_str = col_name.as_str();
            field_mapping.insert(
                col_name_str.to_string(),
                json!({
                    "column": {
                        "name": col_name_str
                    }
                }),
            );
        }

        // Add ObjectType
        objects.push(json!({
            "kind": "ObjectType",
            "version": "v1",
            "definition": {
                "name": type_name,
                "graphql": {
                    "typeName": to_camel_case(&type_name),
                    "inputTypeName": format!("{}Input", to_camel_case(&type_name))
                },
                "fields": fields,
                "dataConnectorTypeMapping": [
                    {
                        "dataConnectorName": "postgres",
                        "dataConnectorObjectType": table_name_str,
                        "fieldMapping": field_mapping
                    }
                ]
            }
        }));

        // Add TypePermissions for admin role to access all fields
        objects.push(json!({
            "kind": "TypePermissions",
            "version": "v1",
            "definition": {
                "typeName": type_name,
                "permissions": [
                    {
                        "role": "admin",
                        "output": {
                            "allowedFields": table_info.columns.keys().map(|k| k.as_str()).collect::<Vec<_>>()
                        }
                    }
                ]
            }
        }));

        // Add BooleanExpressionType
        objects.push(json!({
            "kind": "BooleanExpressionType",
            "version": "v1",
            "definition": {
                "name": format!("{}BoolExp", type_name),
                "operand": {
                    "object": {
                        "type": type_name,
                        "comparableFields": [],
                        "comparableRelationships": []
                    }
                },
                "logicalOperators": {
                    "enable": true
                },
                "isNull": {
                    "enable": true
                },
                "graphql": {
                    "typeName": format!("{}BoolExp", type_name)
                }
            }
        }));

        // Add Model
        objects.push(json!({
            "kind": "Model",
            "version": "v1",
            "definition": {
                "name": type_name,
                "objectType": type_name,
                "source": {
                    "dataConnectorName": "postgres",
                    "collection": table_name_str
                },
                "filterExpressionType": format!("{}BoolExp", type_name),
                "orderableFields": [],
                "graphql": {
                    "selectUniques": [],
                    "selectMany": {
                        "queryRootField": to_camel_case(table_name_str)
                    },
                    "filterInputTypeName": format!("{}FilterInput", type_name),
                    "orderByExpressionType": format!("{}OrderBy", type_name)
                },
                "description": null
            }
        }));

        // Add ModelPermissions for admin role
        objects.push(json!({
            "kind": "ModelPermissions",
            "version": "v1",
            "definition": {
                "modelName": type_name,
                "permissions": [
                    {
                        "role": "admin",
                        "select": {
                            "filter": null
                        }
                    }
                ]
            }
        }));
    }

    // Write metadata file in v2 format with single subgraph
    let metadata = json!({
        "version": "v2",
        "flags": {
            "require_graphql_config": false,
            "require_valid_ndc_v01_version": false,
            "bypass_relation_comparisons_ndc_capability": false,
            "require_nested_array_filtering_capability": false,
            "disallow_scalar_type_names_conflicting_with_inbuilt_types": false,
            "propagate_boolean_expression_deprecation_status": false,
            "require_unique_command_graphql_names": false,
            "allow_partial_supergraph": true,
            "json_session_variables": false,
            "disallow_array_field_compared_with_scalar_boolean_type": false,
            "allow_boolean_expression_fields_without_graphql": true,
            "require_unique_model_graphql_names": false,
            "logical_operators_in_scalar_boolean_expressions": false,
            "disallow_duplicate_names_in_boolean_expressions": false,
            "disallow_multiple_input_object_fields_in_graphql_order_by": false,
            "require_nested_support_for_order_by_expressions": false,
            "disallow_model_v1_ordering_non_scalar_fields": false,
            "disallow_invalid_headers_in_auth_config": false
        },
        "subgraphs": [
            {
                "name": "app",
                "objects": objects
            }
        ]
    });

    let metadata_path = PathBuf::from(output_dir).join("metadata.json");
    let metadata_str = serde_json::to_string_pretty(&metadata)?;
    tokio::fs::write(&metadata_path, metadata_str).await?;

    tracing::info!("OpenDD metadata (v3) written to: {:?}", metadata_path);
    Ok(metadata_path.to_string_lossy().to_string())
}

fn to_pascal_case(s: &str) -> String {
    s.split('_')
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => first.to_uppercase().chain(chars).collect(),
            }
        })
        .collect()
}

fn to_camel_case(s: &str) -> String {
    let parts: Vec<&str> = s.split('_').collect();
    if parts.is_empty() {
        return String::new();
    }

    let mut result = parts[0].to_string();
    for part in &parts[1..] {
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            result.push_str(&first.to_uppercase().to_string());
            result.push_str(&chars.collect::<String>());
        }
    }
    result
}

fn mask_connection_uri(uri: &str) -> String {
    // postgresql://user:password@host:port/database
    if let Some(at_pos) = uri.rfind('@') {
        if let Some(colon_pos) = uri[..at_pos].rfind(':') {
            return format!("{}:****{}", &uri[..colon_pos], &uri[at_pos..]);
        }
    }
    uri.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mask_connection_uri() {
        let uri = "postgresql://user:password@localhost:5432/mydb";
        let masked = mask_connection_uri(uri);
        assert_eq!(masked, "postgresql://user:****@localhost:5432/mydb");
    }

    #[test]
    fn test_to_pascal_case() {
        assert_eq!(to_pascal_case("flex_users"), "FlexUsers");
        assert_eq!(to_pascal_case("flex_model_fields"), "FlexModelFields");
    }

    #[test]
    fn test_to_camel_case() {
        assert_eq!(to_camel_case("flex_users"), "flexUsers");
        assert_eq!(to_camel_case("flex_model_fields"), "flexModelFields");
    }
}
