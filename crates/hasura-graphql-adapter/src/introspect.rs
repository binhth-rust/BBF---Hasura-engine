use std::path::Path;
use ndc_postgres_configuration::{
    environment::ProcessEnvironment,
    introspect,
    write_parsed_configuration,
    ParsedConfiguration,
};
use tracing::info;
use serde_json::json;

/// Introspect PostgreSQL database
pub async fn introspect_database(
    database_url: &str,
    output_dir: &Path,
) -> Result<(ParsedConfiguration, usize), String> {
    info!("🔍 Introspecting database: {}", mask_password(database_url));

    // Create output directory
    tokio::fs::create_dir_all(output_dir)
        .await
        .map_err(|e| format!("Failed to create output directory: {}", e))?;

    // Set environment variable for connection
    unsafe {
        std::env::set_var("CONNECTION_URI", database_url);
    }

    // Create initial configuration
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

    // Run introspection
    let environment = ProcessEnvironment {};
    let parsed_config = ParsedConfiguration::Version4(initial_config);
    let introspected_config = introspect(parsed_config, environment)
        .await
        .map_err(|e| format!("Introspection failed: {}", e))?;

    // Count tables
    let tables_count = match &introspected_config {
        ParsedConfiguration::Version4(config) => config.metadata.tables.0.len(),
        _ => 0,
    };

    // Write configuration.json (needed for NDC connector)
    write_parsed_configuration(introspected_config.clone(), output_dir)
        .await
        .map_err(|e| format!("Failed to write configuration: {}", e))?;

    info!("✅ Introspection complete: {} tables", tables_count);

    Ok((introspected_config, tables_count))
}

/// Generate OpenDD metadata JSON with proper DataConnectorLink
/// This creates metadata that uses NDC connector directly (like HASURA_DIRECT engine does)
#[allow(dead_code)]
pub async fn generate_metadata_json(
    introspected_config: &ParsedConfiguration,
    _connection_uri: &str,
) -> Result<String, String> {
    info!("📝 Generating OpenDD metadata JSON with DataConnectorLink...");

    let config = match introspected_config {
        ParsedConfiguration::Version4(c) => c,
        _ => return Err("Only Version4 configuration is supported".to_string()),
    };

    let tables = &config.metadata.tables.0;
    let table_count = tables.len();

    info!("📊 Found {} tables to include in metadata", table_count);

    // Build complete NDC schema from introspected config
    let mut ndc_scalar_types = serde_json::Map::new();
    let mut ndc_object_types = serde_json::Map::new();
    let mut ndc_collections = Vec::new();

    // Add scalar types from config
    for (scalar_name, _scalar_info) in &config.metadata.scalar_types.0 {
        ndc_scalar_types.insert(
            scalar_name.as_str().to_string(),
            json!({
                "representation": { "type": "string" },
                "aggregate_functions": {},
                "comparison_operators": {
                    "_eq": {
                        "type": "equal",
                        "argument_type": {
                            "type": "named",
                            "name": scalar_name.as_str()
                        }
                    }
                }
            }),
        );
    }

    // Add object types and collections from tables
    for (table_name, table_info) in tables.iter() {
        let table_str = table_name.as_str();
        let type_name = to_pascal_case(table_str);

        // Build fields for object type
        let mut fields = serde_json::Map::new();
        for (col_name, col_info) in &table_info.columns {
            let col_str = col_name.as_str();

            let field_type = match &col_info.r#type {
                ndc_postgres_configuration::version4::metadata::Type::ScalarType(s) => {
                    json!({
                        "type": "named",
                        "name": s.as_str()
                    })
                }
                _ => json!({ "type": "named", "name": "varchar" }),
            };

            fields.insert(
                col_str.to_string(),
                json!({
                    "type": field_type,
                    "description": col_info.description.as_ref().map(|d| d.as_str())
                }),
            );
        }

        // Add object type
        ndc_object_types.insert(
            type_name.clone(),
            json!({
                "fields": fields,
                "description": table_info.description.as_ref().map(|d| d.as_str())
            }),
        );

        // Add collection with required NDC schema fields
        ndc_collections.push(json!({
            "name": table_str,
            "description": table_info.description.as_ref().map(|d| d.as_str()),
            "arguments": {},
            "type": type_name,
            "uniqueness_constraints": {},
            "foreign_keys": {}
        }));
    }

    info!("✅ Generated NDC schema: {} scalar types, {} object types, {} collections",
        ndc_scalar_types.len(), ndc_object_types.len(), ndc_collections.len());

    // Create complete OpenDD metadata with DataConnectorLink
    let metadata = json!({
        "version": "v2",
        "subgraphs": [{
            "name": "default",
            "objects": [{
                "kind": "DataConnectorLink",
                "version": "v1",
                "definition": {
                    "name": "postgres",
                    "url": {
                        "singleUrl": {
                            "value": "http://localhost:8080"
                        }
                    },
                    "schema": {
                        "version": "v0.2",
                        "schema": {
                            "scalar_types": ndc_scalar_types,
                            "object_types": ndc_object_types,
                            "collections": ndc_collections,
                            "functions": [],
                            "procedures": []
                        },
                        "capabilities": {
                            "version": "0.2.0",
                            "capabilities": {
                                "query": {
                                    "aggregates": {},
                                    "variables": {},
                                    "explain": {}
                                },
                                "mutation": {
                                    "transactional": {},
                                    "explain": {}
                                },
                                "relationships": {
                                    "relation_comparisons": {},
                                    "order_by_aggregate": {}
                                }
                            }
                        }
                    }
                }
            }]
        }]
    });

    let metadata_json = serde_json::to_string_pretty(&metadata)
        .map_err(|e| format!("Failed to serialize metadata: {}", e))?;

    info!("✅ OpenDD metadata generated ({} bytes)", metadata_json.len());

    Ok(metadata_json)
}

/// Convert snake_case to PascalCase
#[allow(dead_code)]
fn to_pascal_case(s: &str) -> String {
    s.split('_')
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            }
        })
        .collect()
}

/// Mask password in connection string for logging
fn mask_password(connection_string: &str) -> String {
    if let Some(idx) = connection_string.find("://") {
        if let Some(at_idx) = connection_string[idx + 3..].find('@') {
            let prefix = &connection_string[..idx + 3];
            let after_at = &connection_string[idx + 3 + at_idx..];

            // Extract user part
            if let Some(colon_idx) = connection_string[idx + 3..idx + 3 + at_idx].find(':') {
                let user = &connection_string[idx + 3..idx + 3 + colon_idx];
                return format!("{}{}:***{}", prefix, user, after_at);
            }
        }
    }
    connection_string.to_string()
}
