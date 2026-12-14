use axum::{extract::State, http::StatusCode, response::IntoResponse, Json};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use ndc_postgres_configuration::version4::metadata::mutations::MutationsVersion;

use crate::EngineState;
use crate::routes::NativeQueryEntry;

#[derive(Debug, Deserialize)]
pub struct IntrospectRequest {
    pub connection_uri: String,
    pub output_dir: Option<String>,
    #[serde(default)]
    pub excluded_schemas: Vec<String>,
    #[serde(default)]
    pub unqualified_schemas: Vec<String>,
    #[serde(default = "default_true")]
    pub generate_metadata: bool,
    #[serde(default)]
    pub include_tables: Vec<String>,
    pub mutations_version: Option<String>,
}

fn default_true() -> bool {
    true
}

// Helper function to map database scalar type to GraphQL scalar type name
// CRITICAL: This mapping must be used consistently everywhere (ObjectType fields, OrderableFields, ComparableFields, AggregateExpression)
pub fn db_scalar_to_graphql_type(db_scalar: &str) -> String {
    match db_scalar {
        "varchar" => "Varchar".to_string(),
        "text" => "Text".to_string(),
        "char" => "Char".to_string(),
        "bpchar" => "Bpchar".to_string(),
        "int2" => "Int2".to_string(),
        "int4" => "Int4".to_string(),
        "int8" => "Int8".to_string(),
        "bool" => "Boolean".to_string(),
        "float4" => "Float4".to_string(),
        "float8" => "Float8".to_string(),
        "numeric" => "Numeric".to_string(),
        "money" => "Money".to_string(),
        "timestamptz" => "Timestamptz".to_string(),
        "timestamp" => "Timestamp".to_string(),
        "date" => "Date".to_string(),
        "time" => "Time".to_string(),
        "timetz" => "Timetz".to_string(),
        "uuid" => "Uuid".to_string(),
        "json" => "Json".to_string(),
        "jsonb" => "Jsonb".to_string(),
        "bytea" => "Bytea".to_string(),
        "tsvector" => "Tsvector".to_string(),
        "ltree" => "Ltree".to_string(),
        _ => to_pascal_case(db_scalar)
    }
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

pub async fn handle_introspect_request(
    State(state): State<EngineState>,
    Json(request): Json<IntrospectRequest>,
) -> impl IntoResponse {
    tracing::info!(
        "Received introspection request for connection: {}",
        mask_connection_uri(&request.connection_uri)
    );

    match introspect_and_hot_reload(&state, request).await {
        Ok((config_path, metadata_path, tables_count, cache_key)) => {
            let response = IntrospectResponse {
                success: true,
                message: "Database introspection completed and metadata hot-reloaded".to_string(),
                configuration_path: Some(config_path.clone()),
                metadata_path,
                error: None,
                tables_count: Some(tables_count),
            };
            tracing::info!("✅ Introspection successful and hot-reloaded: {} tables, cache_key: {}", tables_count, cache_key);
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

/// Introspect database và hot reload metadata vào EngineState
async fn introspect_and_hot_reload(
    state: &EngineState,
    request: IntrospectRequest,
) -> anyhow::Result<(String, Option<String>, usize, String)> {
    // 0.5. Load native queries first (populate cache before database introspection)
    tracing::info!("Step 0.5: Loading native queries from SQL files...");
    {
        use crate::services::{
            database_detector::DatabaseType,
            sql_directory_scanner::SqlDirectoryScanner,
        };
        use std::path::PathBuf;
        
        let connection_uri = std::env::var("POSTGRES_DATABASE_URL").unwrap_or_else(|_| {
            "postgresql://flexos_admin:J9a322G340yLbPQ0iA@localhost:5432/flexos".to_string()
        });

        // Detect database type and scan for SQL files
        if let Ok(db_type) = DatabaseType::from_connection_string(&connection_uri) {
            let base_dir = PathBuf::from("./queries");
            let scanner = SqlDirectoryScanner::new(base_dir, db_type);
            
            if scanner.check_database_directory_exists() {
                if let Ok(sql_files) = scanner.scan().await {
                    tracing::info!("Found {} SQL files to scan", sql_files.len());
                    
                    let mut native_queries = Vec::new();
                    for file_info in &sql_files {
                        match crate::routes::introspect_native_queries_simple::extract_native_query_metadata(&connection_uri, file_info).await {
                            Ok(entry) => {
                                tracing::info!("✅ Loaded native query: {}", entry.qualified_name);
                                native_queries.push(entry);
                            }
                            Err(e) => {
                                tracing::warn!("⚠️ Could not load {}: {}", file_info.get_query_name(), e);
                            }
                        }
                    }
                    
                    if !native_queries.is_empty() {
                        let mut cache = state.native_queries_cache.write().await;
                        *cache = native_queries.clone();
                        tracing::info!("✅ Cached {} native queries", native_queries.len());
                    }
                }
            }
        } else {
            tracing::warn!("Could not detect database type for native query loading");
        }
    }

    // 0.75. Query flex_models to get allowed tables
    tracing::info!("Step 0.75: Querying flex_models for allowed tables...");
    let allowed_tables = query_flex_models_tables(&request.connection_uri).await?;
    tracing::info!("✅ Found {} allowed tables from flex_models", allowed_tables.len());

    // 1. Introspect database (all tables)
    tracing::info!("Step 1: Introspecting database...");
    let (config_path, introspected_config, tables_count) = introspect_database_internal(&request).await?;
    tracing::info!("Step 1.5: Will filter {} introspected tables to {} flex_models tables during metadata generation", tables_count, allowed_tables.len());

    // 2. Generate metadata JSON trong memory (không ghi file)
    tracing::info!("Step 2: Generating metadata JSON in memory...");
    let mut metadata_json = generate_complete_metadata(
        &introspected_config,
        &request.output_dir.as_ref().unwrap_or(&"./static/postgres".to_string()),
        &allowed_tables,  // Pass flex_models filter here
        &request.connection_uri,
    )
    .await?;

    // 2.5. Load native queries from EngineState cache and directly add Models to objects array
    tracing::info!("Step 2.5: Checking for native queries in EngineState cache...");
    {
        let cache = state.native_queries_cache.read().await;
        let cached_queries: &Vec<crate::routes::NativeQueryEntry> = &*cache;
        if !cached_queries.is_empty() {
            tracing::info!("🔄 Directly injecting {} native queries into metadata objects array...", cached_queries.len());
            
            // Parse metadata_json to serde_json::Value
            let mut meta: serde_json::Value = serde_json::from_str(&metadata_json)
                .map_err(|e| anyhow::anyhow!("Failed to parse metadata JSON: {}", e))?;
            
            // Build NDC object types for the DataConnectorLink schema
            let ndc_object_types: Vec<(String, serde_json::Value)> = cached_queries
                .iter()
                .map(|nq| {
                    let fields: serde_json::Map<String, serde_json::Value> = nq
                        .columns
                        .iter()
                        .map(|c| {
                            let field_type = if c.nullable {
                                serde_json::json!({ "type": "nullable", "underlying_type": { "type": "named", "name": c.scalar_type } })
                            } else {
                                serde_json::json!({ "type": "named", "name": c.scalar_type })
                            };
                            (
                                c.name.clone(),
                                serde_json::json!({ "type": field_type }),
                            )
                        })
                        .collect();

                    (
                        nq.qualified_name.clone(),
                        serde_json::json!({ "description": nq.description, "fields": fields, "foreign_keys": {} }),
                    )
                })
                .collect();
            
            // Patch DataConnectorLink schema to add NDC object types and collections
            if let Some(subgraphs) = meta.get_mut("subgraphs") {
                if let Some(subgraph_arr) = subgraphs.as_array_mut() {
                    if let Some(subgraph) = subgraph_arr.get_mut(0) {
                        if let Some(objects) = subgraph.get_mut("objects") {
                            if let Some(objects_arr) = objects.as_array_mut() {
                                // First pass: Patch DataConnectorLink to add NDC types
                                tracing::info!("🔧 Pass 1: Patching DataConnectorLink schema...");
                                for obj in objects_arr.iter_mut() {
                                    if obj.get("kind").and_then(|v| v.as_str()) == Some("DataConnectorLink") {
                                        tracing::info!("📝 Found DataConnectorLink, adding NDC object types...");
                                        
                                        // Add NDC object types for result sets
                                        if let Some(otypes) = obj.pointer_mut("/definition/schema/schema/object_types") {
                                            if let Some(map) = otypes.as_object_mut() {
                                                for (type_name, type_def) in &ndc_object_types {
                                                    map.insert(type_name.clone(), type_def.clone());
                                                    tracing::info!("✅ Added NDC object type to schema: {}", type_name);
                                                }
                                            } else {
                                                tracing::warn!("object_types is not a map");
                                            }
                                        } else {
                                            tracing::warn!("Could not find /definition/schema/schema/object_types");
                                        }
                                        
                                        // Add collections for native queries
                                        if let Some(colls) = obj.pointer_mut("/definition/schema/schema/collections") {
                                            if let Some(arr) = colls.as_array_mut() {
                                                for nq in cached_queries {
                                                    let args: serde_json::Map<String, serde_json::Value> = nq
                                                        .arguments
                                                        .iter()
                                                        .map(|a| {
                                                            let ndc_type = if a.nullable {
                                                                serde_json::json!({ "type": "nullable", "underlying_type": { "type": "named", "name": a.scalar_type } })
                                                            } else {
                                                                serde_json::json!({ "type": "named", "name": a.scalar_type })
                                                            };
                                                            (to_camel_case(&a.name), serde_json::json!({ "type": ndc_type }))
                                                        })
                                                        .collect();

                                                    arr.push(serde_json::json!({
                                                        "name": nq.qualified_name,
                                                        "description": nq.description,
                                                        "arguments": args,
                                                        "type": to_pascal_case(&nq.qualified_name),
                                                        "uniqueness_constraints": {},
                                                        "foreign_keys": {},
                                                        "argumentMapping": nq.arguments.iter().map(|a| {
                                                            (to_camel_case(&a.name), serde_json::json!(to_camel_case(&a.name)))
                                                        }).collect::<serde_json::Map<_, _>>()
                                                    }));
                                                    tracing::info!("✅ Added NDC collection: {}", nq.qualified_name);
                                                }
                                            } else {
                                                tracing::warn!("collections is not an array");
                                            }
                                        } else {
                                            tracing::warn!("Could not find /definition/schema/schema/collections");
                                        }
                                        
                                        // Also add functions for native queries
                                        if let Some(funcs) = obj.pointer_mut("/definition/schema/schema/functions") {
                                            if let Some(arr) = funcs.as_array_mut() {
                                                for nq in cached_queries {
                                                    let arguments: serde_json::Map<String, serde_json::Value> = nq
                                                        .arguments
                                                        .iter()
                                                        .map(|a| {
                                                            let ndc_type = if a.nullable {
                                                                serde_json::json!({ "type": "nullable", "underlying_type": { "type": "named", "name": a.scalar_type } })
                                                            } else {
                                                                serde_json::json!({ "type": "named", "name": a.scalar_type })
                                                            };
                                                            (to_camel_case(&a.name), serde_json::json!({ "type": ndc_type }))
                                                        })
                                                        .collect();

                                                    arr.push(serde_json::json!({
                                                        "name": nq.qualified_name,
                                                        "description": nq.description,
                                                        "arguments": arguments,
                                                        "result_type": {
                                                            "type": "array",
                                                            "element_type": {
                                                                "type": "named",
                                                                "name": nq.qualified_name
                                                            }
                                                        }
                                                    }));
                                                    tracing::info!("✅ Added NDC function: {}", nq.qualified_name);
                                                }
                                            } else {
                                                tracing::warn!("functions is not an array");
                                            }
                                        } else {
                                            tracing::warn!("Could not find /definition/schema/schema/functions");
                                        }
                                        
                                        break; // Only one DataConnectorLink
                                    }
                                }
                                
                                // Second pass: Add OpenDD ObjectType + Model for each native query
                                tracing::info!("🔧 Pass 2: Adding OpenDD ObjectTypes and Models...");
                                tracing::info!("📍 Found objects array in metadata with {} existing objects", objects_arr.len());
                                
                                for nq in cached_queries {
                                    let type_name = to_pascal_case(&nq.qualified_name);
                                    let graphql_type_name = format!("NativeQuery{}", type_name);
                                    let graphql_select_name = to_camel_case(&nq.qualified_name);
                                    
                                    tracing::info!("📦 Creating ObjectType and Model for native query: {}", type_name);
                                    
                                    // Create ObjectType
                                    let fields_array: Vec<serde_json::Value> = nq
                                        .columns
                                        .iter()
                                        .map(|c| {
                                            let gql_type_name = db_scalar_to_graphql_type(&c.scalar_type);
                                            let type_str = if c.nullable {
                                                gql_type_name.to_string()
                                            } else {
                                                format!("{}!", gql_type_name)
                                            };
                                            serde_json::json!({
                                                "name": to_camel_case(&c.name),
                                                "type": type_str
                                            })
                                        })
                                        .collect();
                                    
                                    // DataConnector field mapping
                                    let field_mapping: serde_json::Map<String, serde_json::Value> = nq
                                        .columns
                                        .iter()
                                        .map(|c| {
                                            (
                                                to_camel_case(&c.name),
                                                serde_json::json!({ "column": { "name": c.name } }),
                                            )
                                        })
                                        .collect();
                                    
                                    // Add ObjectType
                                    objects_arr.push(serde_json::json!({
                                        "kind": "ObjectType",
                                        "version": "v1",
                                        "definition": {
                                            "name": type_name,
                                            "fields": fields_array,
                                            "description": nq.description,
                                            "graphql": { "typeName": graphql_type_name },
                                            "dataConnectorTypeMapping": [{
                                                "dataConnectorName": "postgres",
                                                "dataConnectorObjectType": nq.qualified_name,
                                                "fieldMapping": field_mapping
                                            }]
                                        }
                                    }));
                                    tracing::info!("✅ Added OpenDD ObjectType: {}", type_name);
                                    
                                    // Add TypePermissions for native query ObjectType to expose fields in GraphQL
                                    let type_permissions = serde_json::json!({
                                        "kind": "TypePermissions",
                                        "version": "v1",
                                        "definition": {
                                            "typeName": type_name,
                                            "permissions": [{
                                                "role": "admin",
                                                "output": {
                                                    "allowedFields": nq.columns.iter().map(|c| to_camel_case(&c.name)).collect::<Vec<_>>()
                                                }
                                            }]
                                        }
                                    });
                                    objects_arr.push(type_permissions);
                                    tracing::info!("✅ Added TypePermissions for: {}", type_name);
                                    
                                    // Create arguments input ObjectType if native query has arguments
                                    if !nq.arguments.is_empty() {
                                        let arguments_input_type = format!("{}Arguments", type_name);
                                        let arguments_fields_array: Vec<serde_json::Value> = nq
                                            .arguments
                                            .iter()
                                            .map(|a| {
                                                let gql_type_name = db_scalar_to_graphql_type(&a.scalar_type);
                                                let type_str = if a.nullable {
                                                    gql_type_name.to_string()
                                                } else {
                                                    format!("{}!", gql_type_name)
                                                };
                                                serde_json::json!({
                                                    "name": to_camel_case(&a.name),
                                                    "type": type_str
                                                })
                                            })
                                            .collect();
                                        
                                        objects_arr.push(serde_json::json!({
                                            "kind": "ObjectType",
                                            "version": "v1",
                                            "definition": {
                                                "name": arguments_input_type,
                                                "fields": arguments_fields_array,
                                                "description": format!("Arguments input type for {}", type_name),
                                                "graphql": { 
                                                    "typeName": format!("{}Input", arguments_input_type)
                                                }
                                            }
                                        }));
                                        tracing::info!("✅ Added Arguments ObjectType: {}Arguments", type_name);
                                    }
                                    
                                    // Create Model
                                    let argument_presets: Vec<serde_json::Value> = nq
                                        .arguments
                                        .iter()
                                        .map(|a| {
                                            let gql_type = db_scalar_to_graphql_type(&a.scalar_type);
                                            let type_str = if a.nullable {
                                                gql_type.to_string()
                                            } else {
                                                format!("{}!", gql_type)
                                            };
                                            serde_json::json!({
                                                "name": to_camel_case(&a.name),
                                                "type": type_str
                                            })
                                        })
                                        .collect();
                                    
                                    let argument_mapping: serde_json::Map<String, serde_json::Value> = nq
                                        .arguments
                                        .iter()
                                        .map(|a| {
                                            (to_camel_case(&a.name), serde_json::json!(to_camel_case(&a.name)))
                                        })
                                        .collect();
                                    
                                    let mut model_graphql = serde_json::json!({
                                        "selectUniques": [],
                                        "selectMany": {
                                            "queryRootField": graphql_select_name
                                        }
                                    });
                                    
                                    // Only set argumentsInputType if there are arguments
                                    if !nq.arguments.is_empty() {
                                        if let Some(obj) = model_graphql.as_object_mut() {
                                            obj.insert("argumentsInputType".to_string(), 
                                                serde_json::json!(format!("{}Arguments", type_name)));
                                        }
                                    }
                                    
                                    let model_obj = serde_json::json!({
                                        "kind": "Model",
                                        "version": "v2",
                                        "definition": {
                                            "name": type_name,
                                            "objectType": type_name,
                                            "arguments": argument_presets,
                                            "source": {
                                                "dataConnectorName": "postgres",
                                                "collection": nq.qualified_name,
                                                "argumentMapping": argument_mapping
                                            },
                                            "graphql": model_graphql,
                                            "description": nq.description
                                        }
                                    });
                                    
                                    objects_arr.push(model_obj);
                                    tracing::info!("✅ Added OpenDD Model: {}", type_name);
                                    
                                    // Add ModelPermissions to allow admin role access
                                    objects_arr.push(serde_json::json!({
                                        "kind": "ModelPermissions",
                                        "version": "v1",
                                        "definition": {
                                            "modelName": type_name,
                                            "permissions": [{
                                                "role": "admin",
                                                "select": { "filter": null }
                                            }]
                                        }
                                    }));
                                    tracing::info!("✅ Added ModelPermissions for: {}", type_name);
                                }
                                
                                tracing::info!("✅ Successfully injected {} native queries into metadata objects array", cached_queries.len());
                            } else {
                                tracing::warn!("Could not get mutable array from subgraph objects");
                            }
                        } else {
                            tracing::warn!("Could not find objects in subgraph");
                        }
                    } else {
                        tracing::warn!("Could not get first subgraph");
                    }
                } else {
                    tracing::warn!("subgraphs is not an array");
                }
            } else {
                tracing::warn!("Could not find subgraphs in metadata");
            }
            
            // Convert modified metadata back to string
            metadata_json = serde_json::to_string(&meta)
                .map_err(|e| anyhow::anyhow!("Failed to serialize modified metadata: {}", e))?;
            
            // Write modified metadata back to disk with native queries
            let default_output_dir = "./static/metadata_generated".to_string();
            let output_dir = request.output_dir.as_ref().unwrap_or(&default_output_dir);
            let metadata_path = std::path::PathBuf::from(output_dir).join("metadata.json");
            tokio::fs::write(&metadata_path, &metadata_json).await
                .map_err(|e| anyhow::anyhow!("Failed to write modified metadata to file: {}", e))?;
            tracing::info!("✅ Modified metadata (with native queries) written to: {:?}", metadata_path);
        } else {
            tracing::info!("No native queries in EngineState cache");
        }
    }

    // 3. Resolve metadata
    tracing::info!("Step 3: Resolving metadata...");
    let metadata = open_dds::Metadata::from_json_str(&metadata_json)?;

    let metadata_resolve_config = metadata_resolve::configuration::Configuration {
        unstable_features: metadata_resolve::configuration::UnstableFeatures::default(),
    };

    let (resolved_metadata, warnings) = metadata_resolve::resolve(metadata, &metadata_resolve_config)
        .map_err(|error| {
            let reports = metadata_resolve::to_fancy_errors(
                &metadata_json,
                &error,
                ariadne::Config::new(),
            );
            for report in reports {
                report
                    .eprint(ariadne::Source::from(&metadata_json))
                    .unwrap();
            }
            anyhow::anyhow!("error building metadata")
        })?;

    crate::state::print_warnings(warnings);

    // 4. Build new GraphQL schema
    tracing::info!("Step 4: Building GraphQL schema...");
    let new_schema = graphql_schema::GDS {
        metadata: std::sync::Arc::new(resolved_metadata.clone()),
    }
    .build_schema()?;

    // 5. Compute cache key
    let cache_key = crate::metadata_cache::compute_cache_key(&request.connection_uri);

    // 6. Update cache
    tracing::info!("Step 5: Updating cache...");
    state.metadata_cache.insert(
        cache_key.clone(),
        std::sync::Arc::new(resolved_metadata.clone()),
        std::sync::Arc::new(new_schema.clone()),
        tables_count,
    ).await;

    // 7. HOT RELOAD - Swap EngineState atomically
    tracing::info!("Step 6: Hot reloading EngineState (atomic swap)...");
    {
        let mut graphql_state = state.graphql_state.write().await;
        *graphql_state = std::sync::Arc::new(new_schema);
    }
    {
        let mut resolved_meta = state.resolved_metadata.write().await;
        *resolved_meta = std::sync::Arc::new(resolved_metadata);
    }

    // 8. RELOAD Direct NDC connector configuration if enabled
    if let Some(ref connector_pool) = state.connector_pool {
        tracing::info!("Step 7: Reloading Direct NDC connector configuration...");

        // Read env vars for database configuration (same as in build_state_with_direct_ndc)
        let database_url = std::env::var("POSTGRES_DATABASE_URL")
            .unwrap_or_else(|_| "postgresql://flexos_admin:J9a322G340yLbPQ0iA@localhost:5432/flexos".to_string());

        let config_dir = std::env::var("POSTGRES_METADATA_PATH")
            .unwrap_or_else(|_| "./static/postgres".to_string());

        // Parse the newly written configuration
        let config_path_buf = std::path::Path::new(&config_dir);
        let parsed_config = ndc_postgres_configuration::parse_configuration(config_path_buf).await?;

        let environment = ndc_postgres_configuration::environment::ProcessEnvironment {};
        let mut configuration = ndc_postgres_configuration::make_runtime_configuration(parsed_config, environment)?;

        // Enable mutations with V2 version (same as in state.rs)
        configuration.mutations_version = Some(query_engine_metadata::metadata::mutations::MutationsVersion::V2);
        configuration.mutations_prefix = Some(String::new());

        tracing::info!("✓ Mutations enabled with version V2 for hot reload");

        // Create connector config
        let connector_config = data_connector_layer::ConnectorConfig {
            name: "postgres".to_string(),
            connector_type: data_connector_layer::ConnectorType::Postgres,
            database_url: database_url.clone(),
            configuration,
        };

        // Reload the connector with new configuration
        connector_pool.reload_connector(connector_config).await?;

        tracing::info!("✓ Direct NDC connector reloaded with new configuration (includes {} tables)", tables_count);
    }

    tracing::info!("✅ HOT RELOAD COMPLETE - GraphQL queries will now use new schema!");

    Ok((config_path, None, tables_count, cache_key))
}

/// Introspect database và return parsed config
async fn introspect_database_internal(
    request: &IntrospectRequest,
) -> anyhow::Result<(String, ndc_postgres_configuration::ParsedConfiguration, usize)> {
    use ndc_postgres_configuration::{
        environment::ProcessEnvironment, introspect, write_parsed_configuration, ParsedConfiguration,
    };

    let output_dir = request
        .output_dir
        .as_ref()
        .unwrap_or(&"./static/postgres".to_string())
        .clone();
    let output_path = PathBuf::from(&output_dir);

    tokio::fs::create_dir_all(&output_path).await?;

    unsafe {
        std::env::set_var("CONNECTION_URI", &request.connection_uri);
    }

    // Parse mutations_version from request
    let mutations_version = request.mutations_version.as_ref().and_then(|v| {
        match v.as_str() {
            "v1" => Some(MutationsVersion::V1),
            "v2" => Some(MutationsVersion::V2),
            _ => None,
        }
    });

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
        mutations_version,
    };

    tracing::info!("Starting database introspection...");

    // Read existing native queries before introspection
    let existing_native_queries = read_native_queries_from_config(&output_dir)
        .await
        .unwrap_or_else(|_| serde_json::json!({}));
    
    let has_native_queries = existing_native_queries.as_object().map(|m| !m.is_empty()).unwrap_or(false);
    if has_native_queries {
        let count = existing_native_queries.as_object().map(|m| m.len()).unwrap_or(0);
        tracing::info!("Preserving {} existing native queries during introspection", count);
    }

    let environment = ProcessEnvironment {};
    let parsed_config = ParsedConfiguration::Version4(initial_config);
    let introspected_config = introspect(parsed_config, environment).await?;

    tracing::info!("Introspection completed, writing configuration...");

    let tables_count = match &introspected_config {
        ParsedConfiguration::Version4(config) => config.metadata.tables.0.len(),
        _ => 0,
    };

    write_parsed_configuration(introspected_config.clone(), &output_path).await?;

    // Restore native queries to configuration.json after write
    if has_native_queries {
        let count = existing_native_queries.as_object().map(|m| m.len()).unwrap_or(0);
        restore_native_queries_to_config(&output_dir, &existing_native_queries).await?;
        tracing::info!("✅ Restored {} native queries to configuration.json", count);
    }

    let config_file = output_path.join("configuration.json");
    let config_path = config_file.to_string_lossy().to_string();

    Ok((config_path, introspected_config, tables_count))
}

// Struct to hold foreign key relationship info
#[derive(Debug, Clone)]
pub struct ForeignKeyRelationship {
    pub from_table: String,
    pub from_column: String,
    pub to_table: String,
    pub to_column: String,
    pub constraint_name: String,
}

// Query foreign keys from database
async fn query_foreign_keys(connection_uri: &str) -> anyhow::Result<Vec<ForeignKeyRelationship>> {
    use sqlx::postgres::PgPoolOptions;
    use sqlx::Row;

    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(connection_uri)
        .await?;

    let query = r#"
        SELECT
            tc.table_schema || '_' || tc.table_name as from_table,
            kcu.column_name as from_column,
            ccu.table_schema || '_' || ccu.table_name AS to_table,
            ccu.column_name AS to_column,
            tc.constraint_name
        FROM information_schema.table_constraints AS tc
        JOIN information_schema.key_column_usage AS kcu
          ON tc.constraint_name = kcu.constraint_name
          AND tc.table_schema = kcu.table_schema
        JOIN information_schema.constraint_column_usage AS ccu
          ON ccu.constraint_name = tc.constraint_name
          AND ccu.table_schema = tc.table_schema
        WHERE tc.constraint_type = 'FOREIGN KEY'
          AND tc.table_schema NOT IN ('pg_catalog', 'information_schema')
    "#;

    let rows = sqlx::query(query).fetch_all(&pool).await?;

    let mut relationships = Vec::new();
    for row in rows {
        relationships.push(ForeignKeyRelationship {
            from_table: row.get("from_table"),
            from_column: row.get("from_column"),
            to_table: row.get("to_table"),
            to_column: row.get("to_column"),
            constraint_name: row.get("constraint_name"),
        });
    }

    pool.close().await;

    tracing::info!("Found {} foreign key relationships", relationships.len());
    Ok(relationships)
}

// Query virtual relationships from flex_model_fields metadata table
// This is needed when database has NO physical FK constraints
async fn query_virtual_relationships_from_metadata(connection_uri: &str) -> anyhow::Result<Vec<ForeignKeyRelationship>> {
    use sqlx::postgres::PgPoolOptions;
    use sqlx::Row;

    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(connection_uri)
        .await?;

    let query = r#"
        SELECT
            fm."tableSchema" || '_' || fm."tableName" as from_table,
            fmf."columnName" as from_column,
            fmt."tableSchema" || '_' || fmt."tableName" AS to_table,
            fmf."referenceKeyName" AS to_column,
            'virtual_' || fm."modelName" || '_' || fmf."fieldName" as constraint_name
        FROM flexcore.flex_model_fields fmf
        JOIN flexcore.flex_models fm ON fmf."modelId" = fm.id
        LEFT JOIN flexcore.flex_models fmt ON fmt."modelName" = fmf."referenceModelName"
        WHERE fmf."referenceModelName" IS NOT NULL
          AND fmf."isForeignKey" = true
          AND fm."tableSchema" IS NOT NULL
          AND fm."tableName" IS NOT NULL
          AND fmt."tableSchema" IS NOT NULL
          AND fmt."tableName" IS NOT NULL
    "#;

    let rows = sqlx::query(query).fetch_all(&pool).await?;

    let mut relationships = Vec::new();
    for row in rows {
        relationships.push(ForeignKeyRelationship {
            from_table: row.get("from_table"),
            from_column: row.get("from_column"),
            to_table: row.get("to_table"),
            to_column: row.get("to_column"),
            constraint_name: row.get("constraint_name"),
        });
    }

    pool.close().await;

    tracing::info!("Found {} virtual relationships from flex_model_fields", relationships.len());
    Ok(relationships)
}

pub async fn generate_complete_metadata(
    config: &ndc_postgres_configuration::ParsedConfiguration,
    output_dir: &str,
    include_tables: &[String],
    connection_uri: &str,
) -> anyhow::Result<String> {
    use serde_json::json;
    use std::collections::{HashSet, HashMap};

    tracing::info!("🚀 Generating COMPLETE metadata with Query/Mutation/Subscription support");

    let full_config = match config {
        ndc_postgres_configuration::ParsedConfiguration::Version4(c) => c,
        _ => anyhow::bail!("Only Version4 configuration is supported"),
    };

    let all_tables = &full_config.metadata.tables.0;

    // Filter tables by include_tables if provided (flex_models filter)
    use std::collections::BTreeMap;
    let filtered_tables_owned: BTreeMap<_, _> = if !include_tables.is_empty() {
        let allowed_set: HashSet<String> = include_tables.iter().cloned().collect();

        // Debug: write full analysis to file
        if let Ok(mut f) = std::fs::File::create("/tmp/table_names_debug.txt") {
            use std::io::Write;
            let _ = writeln!(f, "=== COUNTS ===");
            let _ = writeln!(f, "Allowed from flex_models: {}", include_tables.len());
            let _ = writeln!(f, "Introspected from NDC: {}", all_tables.len());

            let _ = writeln!(f, "\n=== SAMPLE ALLOWED (first 10) ===");
            for (i, name) in include_tables.iter().take(10).enumerate() {
                let _ = writeln!(f, "[{}] '{}'", i, name);
            }

            let _ = writeln!(f, "\n=== SAMPLE INTROSPECTED (first 10) ===");
            for (i, (table_name, _)) in all_tables.iter().take(10).enumerate() {
                let _ = writeln!(f, "[{}] '{}'", i, table_name.as_str());
            }

            // Find tables in allowed but NOT in introspected
            let introspected_set: HashSet<String> = all_tables.keys()
                .map(|k| k.as_str().to_string())
                .collect();
            let missing_in_introspected: Vec<_> = include_tables.iter()
                .filter(|name| !introspected_set.contains(*name))
                .take(20)
                .collect();

            let _ = writeln!(f, "\n=== MISSING IN INTROSPECTED (up to 20) ===");
            let _ = writeln!(f, "Count: {}", missing_in_introspected.len());
            for (i, name) in missing_in_introspected.iter().enumerate() {
                let _ = writeln!(f, "[{}] '{}'", i, name);
            }
        }

        all_tables.iter()
            .filter(|(table_name, _)| {
                let full_name = table_name.as_str().to_string();

                // Allow base tables from flex_models
                if allowed_set.contains(&full_name) {
                    return true;
                }

                // Also allow snapshot tables if their base table is allowed
                if full_name.ends_with("Snap") {
                    let base_table = full_name.trim_end_matches("Snap");
                    if allowed_set.contains(base_table) {
                        return true;
                    }
                }

                false
            })
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    } else {
        all_tables.clone()
    };
    let filtered_tables = &filtered_tables_owned;

    tracing::info!("📊 Filtered to {} tables (from {} introspected)", filtered_tables.len(), all_tables.len());

    // Query BOTH physical FKs AND virtual relationships from metadata
    tracing::info!("🔍 Querying relationships from database and metadata...");
    let mut base_foreign_keys = query_foreign_keys(connection_uri).await?;

    // If no physical FKs found, try to get virtual relationships from flex_model_fields
    if base_foreign_keys.is_empty() {
        tracing::info!("   No physical FK constraints found, querying virtual relationships from flex_model_fields...");
        let virtual_rels = query_virtual_relationships_from_metadata(connection_uri).await.unwrap_or_else(|e| {
            tracing::warn!("   Failed to query virtual relationships: {}", e);
            Vec::new()
        });
        base_foreign_keys = virtual_rels;
    }

    tracing::info!("   Base relationships (from non-snapshot tables): {}", base_foreign_keys.len());

    // 🆕 AUGMENT WITH SNAPSHOT RELATIONSHIPS
    // Collect all table names (schema_table format) from introspected config
    // Collect all table names (after filtering)
    let all_table_names: Vec<String> = filtered_tables.keys().map(|k| k.as_str().to_string()).collect();

    tracing::info!("📸 Checking for snapshot tables...");
    let snapshot_count = all_table_names.iter().filter(|t| t.ends_with("Snap")).count();
    tracing::info!("   Found {} snapshot tables out of {} total tables", snapshot_count, all_table_names.len());

    // Augment base FK relationships with virtual snapshot relationships (X2 multiplier)
    // Input: base FKs from non-snapshot tables
    // Output: base FKs + virtual snapshot FKs (each base FK generates 2 virtual FKs for snapshot)
    let foreign_keys = crate::routes::introspect_snapshot::augment_with_snapshot_relationships(
        base_foreign_keys,
        &all_table_names
    );
    // Now foreign_keys contains: base FKs + snapshot virtual FKs

    // Build unified relationship mapping: table_name -> Vec<(relationship_name, target_type_name)>
    // Used by BOTH BooleanExpressionType generation AND Relationship objects generation
    let mut relationship_map: HashMap<String, Vec<(String, String)>> = HashMap::new();

    // Build a map to check uniqueness constraints for determining one-to-one vs one-to-many
    let all_tables_map = &filtered_tables;
    let mut unique_columns_map: HashMap<String, HashSet<String>> = HashMap::new();
    for (table_name, table_info) in all_tables_map.iter() {
        let table_name_str = table_name.as_str().to_string();
        let mut unique_cols = HashSet::new();
        for (_, constraint) in &table_info.uniqueness_constraints.0 {
            if constraint.0.len() == 1 {
                if let Some(col_name) = constraint.0.first() {
                    unique_cols.insert(col_name.as_str().to_string());
                }
            }
        }
        unique_columns_map.insert(table_name_str, unique_cols);
    }

    // Track which (from_table, to_table) pairs we've already created reverse relationships for
    let mut reverse_rels_created: HashSet<(String, String)> = HashSet::new();

    // Track used relationship names per table to handle duplicates (same as Relationship objects generation)
    let mut used_relationship_names_map: HashMap<String, HashSet<String>> = HashMap::new();

    // Track actual generated relationship names (after all transformations) for BooleanExpressionType
    // Shared between loop 1 (relationship_map) and loop 2 (Relationship objects)
    let mut actual_relationship_names: HashMap<String, Vec<(String, String)>> = HashMap::new();

    // Map FK signature to final relationship name for loop 2 lookup
    // Key: (from_table, to_table, from_column, to_column), Value: (forward_rel_name, reverse_rel_name_opt)
    let mut fk_to_relationship_name: HashMap<(String, String, String, String), (String, Option<String>)> = HashMap::new();

    // Pre-build a map of table_name -> column_names for field conflict checking
    let table_column_names: HashMap<String, Vec<String>> = filtered_tables
        .iter()
        .map(|(table_name, table_info)| {
            let columns: Vec<String> = table_info.columns.keys()
                .map(|k| to_camel_case(k.as_str()))
                .collect();
            (table_name.as_str().to_string(), columns)
        })
        .collect();

    for fk in &foreign_keys {
        let from_table = &fk.from_table;
        let to_table = &fk.to_table;
        let from_type_name = to_graphql_type_name(from_table);
        let to_type_name = to_graphql_type_name(to_table);

        // Debug: log ALL constraint names to see Base→Snapshot FKs
        if fk.constraint_name.contains("base") && fk.constraint_name.contains("snapshot") {
            tracing::info!("🔎 DEBUG FK constraint: {} (from: {}, to: {})", fk.constraint_name, from_table, to_table);
        }

        // Forward relationship: from_table -> to_table (based on column name)
        let mut base_relationship_name = if fk.from_column.ends_with("_id") {
            to_camel_case(&fk.from_column[..fk.from_column.len() - 3])
        } else if fk.from_column.ends_with("_by") {
            format!("{}User", to_camel_case(&fk.from_column))
        } else {
            to_camel_case(&fk.from_column)
        };

        // For snapshot virtual relationships: add By{Column} suffix for clarity
        // Snapshot→Snapshot: {targetTable}SnapshotBy{Column}
        // Snapshot→Base: {targetTable}By{Column}
        // Base→Snapshot (incoming array): {snapshotTable}SnapshotsBy{Field}
        if fk.constraint_name.contains("snapshot_to_snapshot") {
            // Strip table prefix from column name
            let column_name_stripped = {
                let col = &fk.from_column;
                let table_parts: Vec<&str> = fk.to_table.split('_').collect();
                let shortened_table = if table_parts.len() >= 3 {
                    table_parts[2..].join("_").replace("Snap", "").replace("Snap", "")
                } else {
                    fk.to_table.replace("Snap", "").replace("Snap", "")
                };

                if col.starts_with(&format!("{}_", shortened_table)) {
                    &col[shortened_table.len() + 1..]
                } else {
                    col
                }
            };

            let target_table_name = to_graphql_type_name(&fk.to_table.trim_end_matches("Snap"));
            let column_name = to_graphql_type_name(column_name_stripped);
            let column_name_pascal = {
                let mut chars = column_name.chars();
                match chars.next() {
                    None => String::new(),
                    Some(first) => first.to_uppercase().chain(chars).collect(),
                }
            };
            base_relationship_name = format!("{}SnapBy{}", target_table_name, column_name_pascal);
        } else if fk.constraint_name.contains("snapshot_to_base") {
            // Strip table prefix from column name
            let column_name_stripped = {
                let col = &fk.from_column;
                let table_parts: Vec<&str> = fk.to_table.split('_').collect();
                let shortened_table = if table_parts.len() >= 3 {
                    table_parts[2..].join("_")
                } else {
                    fk.to_table.to_string()
                };

                if col.starts_with(&format!("{}_", shortened_table)) {
                    &col[shortened_table.len() + 1..]
                } else {
                    col
                }
            };

            let target_table_name = to_graphql_type_name(&fk.to_table);
            let column_name = to_graphql_type_name(column_name_stripped);
            let column_name_pascal = {
                let mut chars = column_name.chars();
                match chars.next() {
                    None => String::new(),
                    Some(first) => first.to_uppercase().chain(chars).collect(),
                }
            };
            base_relationship_name = format!("{}By{}", target_table_name, column_name_pascal);
        } else if fk.constraint_name.contains("_source_base_to_snapshot") || fk.constraint_name.contains("_target_base_to_snapshot") {
            // Base→Snapshot: {snapshotTable}SnapshotsBy{Field}
            // fk.to_table = snapshot table (e.g., DLCBenPha_Snapshot)
            // fk.to_column = field in snapshot table
            let snapshot_table_name = to_graphql_type_name(&fk.to_table.trim_end_matches("Snap"));
            let field_name = to_graphql_type_name(&fk.to_column);
            base_relationship_name = format!("{}SnapshotsBy{}", snapshot_table_name, field_name);
            tracing::info!("🔍 Base→Snapshot FK: {} → {} (constraint: {}, name: {})",
                from_table, to_table, fk.constraint_name, base_relationship_name);
        }

        // Check field conflict based on relationship type:
        // - snapshot_to_snapshot: no suffix, check conflict like base FKs
        // - snapshot_to_base: has Base suffix, skip conflict check
        // - base_to_snapshot: has table+field name, skip conflict check
        // - base FKs: check field conflict and add {TargetTable}By{relationshipName} format
        let mut final_relationship_name = if fk.constraint_name.contains("snapshot_to_base") || fk.constraint_name.contains("base_to_snapshot") {
            // Skip field conflict check (have suffixes)
            base_relationship_name.clone()
        } else if let Some(field_names) = table_column_names.get(from_table) {
            // For base FKs and snapshot_to_snapshot: check field conflict and add {TargetTable}By{relationshipName}
            if field_names.contains(&base_relationship_name) {
                format!("{}By{}", to_type_name.clone(), base_relationship_name)
            } else {
                base_relationship_name.clone()
            }
        } else {
            base_relationship_name.clone()
        };

        // Check for duplicate relationship names and add By{Column} suffix for ALL duplicates
        let used_names = used_relationship_names_map
            .entry(from_table.clone())
            .or_insert_with(HashSet::new);

        if used_names.contains(&final_relationship_name) {
            // Add By{Column} suffix for ALL duplicate relationships (snapshot, virtual, or base)
            let column_name = to_graphql_type_name(&fk.from_column);
            let column_name_pascal = {
                let mut chars = column_name.chars();
                match chars.next() {
                    None => String::new(),
                    Some(first) => first.to_uppercase().chain(chars).collect(),
                }
            };
            final_relationship_name = format!("{}By{}", final_relationship_name, column_name_pascal);

            // If still duplicate after By{Column}, add numeric suffix
            if used_names.contains(&final_relationship_name) {
                let mut counter = 2;
                let original_name = final_relationship_name.clone();
                while used_names.contains(&final_relationship_name) {
                    final_relationship_name = format!("{}{}", original_name, counter);
                    counter += 1;
                }
            }
        }

        used_names.insert(final_relationship_name.clone());

        // Store forward relationship: from_table -> (relationship_name, target_type_name)
        relationship_map
            .entry(from_table.clone())
            .or_insert_with(Vec::new)
            .push((final_relationship_name.clone(), to_type_name.clone()));

        // Track in actual_relationship_names for Relationship objects generation
        // Only add if not already present (avoid duplicates from multiple FKs with same resolved name)
        let entry = actual_relationship_names
            .entry(from_table.clone())
            .or_insert_with(Vec::new);
        if !entry.iter().any(|(name, _)| name == &final_relationship_name) {
            entry.push((final_relationship_name.clone(), to_type_name.clone()));
        }

        // Store FK signature -> forward relationship name mapping for loop 2 lookup
        let fk_key = (from_table.clone(), to_table.clone(), fk.from_column.clone(), fk.to_column.clone());
        fk_to_relationship_name.insert(fk_key.clone(), (final_relationship_name, None));

        // Reverse relationship: to_table -> from_table (ONE per table pair, not per FK)
        // Skip reverse for base_to_snapshot FKs (self-reference, no reverse needed)
        let pair_key = (from_table.clone(), to_table.clone());
        if !fk.constraint_name.contains("_source_base_to_snapshot")
            && !fk.constraint_name.contains("_target_base_to_snapshot")
            && !reverse_rels_created.contains(&pair_key) {
            // Always add By{Column} suffix to reverse relationships for clarity
            let base_name = to_camel_case(from_table);

            // Strip target table prefix from column name
            // Column examples: DLC_BenPha_idBanGhi, dlc_ben_pha_id_ban_ghi
            // Table: cdbvn_kchtdb_DLC_BenPha -> extract DLC_BenPha as prefix
            let column_name_stripped = {
                let col = &fk.from_column;

                // Extract shortened table name (remove database prefix)
                let table_parts: Vec<&str> = to_table.split('_').collect();
                let shortened_table = if table_parts.len() >= 3 {
                    // Skip first 2 parts (cdbvn, kchtdb), keep rest as-is (preserve case)
                    table_parts[2..].join("_").replace("Snap", "").replace("Snap", "")
                } else {
                    to_table.replace("Snap", "").replace("Snap", "")
                };

                // Try matching with trailing underscore
                if col.starts_with(&format!("{}_", shortened_table)) {
                    &col[shortened_table.len() + 1..]
                } else {
                    col
                }
            };

            let column_name = to_graphql_type_name(column_name_stripped);
            let column_name_pascal = {
                let mut chars = column_name.chars();
                match chars.next() {
                    None => String::new(),
                    Some(first) => first.to_uppercase().chain(chars).collect(),
                }
            };
            let mut simple_rel_name = format!("{}By{}", base_name, column_name_pascal);

            // Check if reverse relationship name conflicts with existing fields
            if let Some(field_names) = table_column_names.get(to_table) {
                if field_names.contains(&simple_rel_name) {
                    simple_rel_name = format!("{}Rel", simple_rel_name);
                }
            }

            // Check for duplicate reverse relationship names
            let used_reverse_names = used_relationship_names_map
                .entry(to_table.clone())
                .or_insert_with(HashSet::new);

            if used_reverse_names.contains(&simple_rel_name) {
                // Add numeric suffix if By{Column} still duplicates
                let mut counter = 2;
                let original_name = simple_rel_name.clone();
                while used_reverse_names.contains(&simple_rel_name) {
                    simple_rel_name = format!("{}{}", original_name, counter);
                    counter += 1;
                }
            }

            used_reverse_names.insert(simple_rel_name.clone());

            relationship_map
                .entry(to_table.clone())
                .or_insert_with(Vec::new)
                .push((simple_rel_name.clone(), from_type_name.clone()));

            // Track in actual_relationship_names for Relationship objects generation
            // Only add if not already present (avoid duplicates)
            let entry = actual_relationship_names
                .entry(to_table.clone())
                .or_insert_with(Vec::new);
            if !entry.iter().any(|(name, _)| name == &simple_rel_name) {
                entry.push((simple_rel_name.clone(), from_type_name.clone()));
            }

            // Update FK mapping with reverse relationship name
            let fk_key = (from_table.clone(), to_table.clone(), fk.from_column.clone(), fk.to_column.clone());
            if let Some(entry) = fk_to_relationship_name.get_mut(&fk_key) {
                entry.1 = Some(simple_rel_name);
            }

            reverse_rels_created.insert(pair_key);
        }
    }

    tracing::info!("Built relationship mappings for {} tables from {} foreign keys",
        relationship_map.len(), foreign_keys.len());

    // Log sample tables with relationships
    for (table, rels) in relationship_map.iter().take(3) {
        tracing::info!("  Sample: Table '{}' has {} relationships", table, rels.len());
    }

    // Use filtered tables directly (already filtered above by flex_models)
    let tables_to_process: Vec<_> = filtered_tables.iter().collect();

    tracing::info!(
        "Generating COMPLETE production-ready metadata for {} tables",
        tables_to_process.len()
    );

    let mut used_scalar_types = HashSet::new();
    for (_, table_info) in tables_to_process.iter() {
        for (col_name, col_info) in &table_info.columns {
            if let ndc_postgres_configuration::version4::metadata::Type::ScalarType(scalar) =
                &col_info.r#type
            {
                let scalar_str = scalar.as_str().to_string();
                tracing::debug!("Column {} has scalar type: {}", col_name.as_str(), scalar_str);
                used_scalar_types.insert(scalar_str);
            }
        }
    }

    let mut objects = Vec::new();

    // BUILD COMPLETE NDC SCHEMA from metadata
    let metadata = &full_config.metadata;

    // Build scalar_types - for now use EMPTY aggregate_functions and comparison_operators
    // (matching the working v0.2 example format)
    let mut ndc_scalar_types = serde_json::Map::new();
    for (scalar_name, scalar_info) in &metadata.scalar_types.0 {
        // Map TypeRepresentation correctly
        let representation = if let Some(ref type_rep) = scalar_info.type_representation {
            map_type_representation_from_ndc_config(type_rep)
        } else {
            json!({"type": "string"})
        };

        // Add basic comparison operators for relationships to work
        let comparison_operators = json!({
            "_eq": {
                "type": "equal",
                "argument_type": {
                    "type": "named",
                    "name": scalar_name.as_str()
                }
            },
            "_neq": {
                "type": "custom",
                "argument_type": {
                    "type": "named",
                    "name": scalar_name.as_str()
                }
            }
        });

        // Add aggregate functions for numeric types
        // NDC v0.2: Custom variant needs result_type, Max/Min don't
        // ALL types support count_distinct, min, max
        let aggregate_functions = if matches!(scalar_name.as_str(),
            "int2" | "int4" | "int8" | "float4" | "float8" | "numeric"
        ) {
            let result_type = json!({"type": "named", "name": scalar_name.as_str()});
            json!({
                "sum": {"type": "custom", "result_type": result_type},
                "avg": {"type": "custom", "result_type": result_type},
                "min": {"type": "min"},
                "max": {"type": "max"},
                "stddev": {"type": "custom", "result_type": result_type},
                "stddev_pop": {"type": "custom", "result_type": result_type},
                "stddev_samp": {"type": "custom", "result_type": result_type},
                "var_pop": {"type": "custom", "result_type": result_type},
                "var_samp": {"type": "custom", "result_type": result_type},
                "variance": {"type": "custom", "result_type": result_type},
                "count_distinct": {"type": "custom", "result_type": json!({"type": "named", "name": "int4"})}
            })
        } else {
            // Non-numeric types: count_distinct, min, max only
            json!({
                "count_distinct": {"type": "custom", "result_type": json!({"type": "named", "name": "int4"})},
                "min": {"type": "min"},
                "max": {"type": "max"}
            })
        };

        ndc_scalar_types.insert(scalar_name.as_str().to_string(), json!({
            "representation": representation,
            "aggregate_functions": aggregate_functions,
            "comparison_operators": comparison_operators
        }));
    }

    // Build collections, object_types, and procedures for mutations
    let mut ndc_collections = Vec::new();
    let mut ndc_object_types = serde_json::Map::new();
    let mut ndc_procedures = Vec::new();

    // Build HashMap to map table_name -> uniqueness_constraints
    // For Snapshot tables, map to Base table's constraints
    let mut table_constraints_map: std::collections::HashMap<String, &ndc_postgres_configuration::version4::metadata::UniquenessConstraints> = std::collections::HashMap::new();
    for (table_name, table_info) in tables_to_process.iter() {
        let table_name_str = table_name.as_str();

        if table_name_str.ends_with("Snap") || table_name_str.ends_with("_Snapshot") {
            // Find base table
            let base_table_name = if table_name_str.ends_with("Snap") {
                &table_name_str[..table_name_str.len() - 4]
            } else {
                &table_name_str[..table_name_str.len() - 9]
            };

            // Find base table constraints
            if let Some((_, base_table_info)) = tables_to_process.iter()
                .find(|(name, _)| name.as_str() == base_table_name) {
                table_constraints_map.insert(table_name_str.to_string(), &base_table_info.uniqueness_constraints);
            } else {
                table_constraints_map.insert(table_name_str.to_string(), &table_info.uniqueness_constraints);
            }
        } else {
            table_constraints_map.insert(table_name_str.to_string(), &table_info.uniqueness_constraints);
        }
    }

    for (table_name, table_info) in tables_to_process.iter() {
        let table_name_str = table_name.as_str();

        // Build fields for NDC object type
        let mut ndc_fields = serde_json::Map::new();
        for (col_name, col_info) in &table_info.columns {
            // For NDC schema, field type is the Type object itself, not wrapped
            let field_type = column_to_ndc_type(col_info);
            ndc_fields.insert(col_name.as_str().to_string(), json!({
                "type": field_type,
                "description": col_info.description
            }));
        }

        ndc_object_types.insert(table_name_str.to_string(), json!({
            "description": table_info.description,
            "fields": ndc_fields.clone(),
            "foreign_keys": {}
        }));

        // Build uniqueness_constraints from metadata
        let uniqueness_constraints: serde_json::Map<String, serde_json::Value> = table_info
            .uniqueness_constraints
            .0
            .iter()
            .map(|(constraint_name, constraint)| {
                (
                    constraint_name.as_str().to_string(),
                    json!({
                        "unique_columns": constraint.0.iter().map(|col| col.as_str()).collect::<Vec<_>>()
                    })
                )
            })
            .collect();

        ndc_collections.push(json!({
            "name": table_name_str,
            "description": table_info.description,
            "arguments": {},
            "type": table_name_str,
            "uniqueness_constraints": uniqueness_constraints,
            "foreign_keys": {}
        }));

        // Build mutation procedures (insert, update, delete)
        // Use table type directly instead of separate input types

        // 1. INSERT procedure
        ndc_procedures.push(json!({
            "name": format!("insert_{}", table_name_str),
            "description": format!("Insert rows into {}", table_name_str),
            "arguments": {
                "objects": {
                    "type": {
                        "type": "array",
                        "element_type": {
                            "type": "named",
                            "name": table_name_str  // Array of table type
                        }
                    }
                }
            },
            "result_type": {
                "type": "array",
                "element_type": {
                    "type": "named",
                    "name": table_name_str
                }
            }
        }));

        // 2. UPDATE and DELETE procedures (only if table has primary key)
        if let Some(pk_col) = get_primary_key_column(table_info) {
            let pk_type = get_column_scalar_type(table_info, &pk_col);

            // Check mutations_version from config to determine argument names
            let (pk_arg_name, update_arg_name) = match full_config.mutations_version {
                Some(MutationsVersion::V2) => {
                    // v2: use key_ prefix for pk and update_columns for update data
                    (format!("key_{}", pk_col), "update_columns".to_string())
                },
                _ => {
                    // v1 or None: use plain pk name and _set
                    (pk_col.clone(), "_set".to_string())
                }
            };

            // UPDATE procedure - use table type directly
            ndc_procedures.push(json!({
                "name": format!("update_{}_by_{}", table_name_str, pk_col),
                "description": format!("Update rows in {} by {}", table_name_str, pk_col),
                "arguments": {
                    pk_arg_name.clone(): {
                        "type": {
                            "type": "named",
                            "name": pk_type.clone()
                        }
                    },
                    update_arg_name: {
                        "type": {
                            "type": "named",
                            "name": table_name_str  // Use table type directly
                        }
                    }
                },
                "result_type": {
                    "type": "array",
                    "element_type": {
                        "type": "named",
                        "name": table_name_str
                    }
                }
            }));

            // DELETE procedure
            ndc_procedures.push(json!({
                "name": format!("delete_{}_by_{}", table_name_str, pk_col),
                "description": format!("Delete a row from {} by {}", table_name_str, pk_col),
                "arguments": {
                    pk_arg_name: {
                        "type": {
                            "type": "named",
                            "name": pk_type
                        }
                    }
                },
                "result_type": {
                    "type": "nullable",
                    "underlying_type": {
                        "type": "named",
                        "name": table_name_str
                    }
                }
            }));
        }

        // 3. UPDATE and DELETE procedures for UNIQUE constraints (non-PK)
        // For Snapshot tables, use UNIQUE constraints from Base table (via HashMap)
        let constraints_to_use = table_constraints_map.get(table_name_str)
            .map(|c| &c.0)
            .unwrap_or(&table_info.uniqueness_constraints.0);

        tracing::info!("🔍 Processing UNIQUE constraints for table {}: {} constraints found",
            table_name_str, constraints_to_use.len());

        // Track processed column combinations to avoid duplicates (e.g., uq_X and X_key with same columns)
        let mut processed_col_combinations: std::collections::HashSet<String> = std::collections::HashSet::new();

        for (constraint_name, constraint) in constraints_to_use {
            tracing::info!("  🔎 Checking constraint: {} with {} columns",
                constraint_name.as_str(), constraint.0.len());

            // Skip primary key constraint (already handled above)
            let constraint_str = constraint_name.as_str();
            if constraint_str.contains("pkey") || constraint_str.contains("_pk") {
                tracing::info!("  ⏭️  Skipping PK constraint: {}", constraint_str);
                continue;
            }

            // Create mutations for all UNIQUE constraints (single or multi-column)
            if !constraint.0.is_empty() {
                let unique_cols: Vec<String> = constraint.0.iter()
                    .map(|col| col.as_str().to_string())
                    .collect();

                // Build key from sorted column names to detect duplicates
                let mut sorted_cols = unique_cols.clone();
                sorted_cols.sort();
                let col_key = sorted_cols.join(",");

                // Skip if already processed this column combination
                if processed_col_combinations.contains(&col_key) {
                    tracing::info!("  ⏭️  Skipping duplicate constraint on columns: {}", col_key);
                    continue;
                }
                processed_col_combinations.insert(col_key);

                // Build procedure name suffix from column names
                let proc_suffix = unique_cols.join("_and_");

                // Build arguments object
                let mut update_args = serde_json::Map::new();
                let mut delete_args = serde_json::Map::new();

                for col in &unique_cols {
                    let col_type = get_column_scalar_type(table_info, col);

                    // Argument name based on mutations_version
                    let arg_name = match full_config.mutations_version {
                        Some(MutationsVersion::V2) => format!("key_{}", col),
                        _ => col.to_string()
                    };

                    let type_def = json!({
                        "type": {
                            "type": "named",
                            "name": col_type
                        }
                    });

                    update_args.insert(arg_name.clone(), type_def.clone());
                    delete_args.insert(arg_name, type_def);
                }

                // Add update_columns argument
                let update_arg_name = match full_config.mutations_version {
                    Some(MutationsVersion::V2) => "update_columns",
                    _ => "_set"
                };

                update_args.insert(
                    update_arg_name.to_string(),
                    json!({
                        "type": {
                            "type": "named",
                            "name": table_name_str
                        }
                    })
                );

                // UPDATE procedure by UNIQUE columns
                ndc_procedures.push(json!({
                    "name": format!("update_{}_by_{}", table_name_str, proc_suffix),
                    "description": format!("Update rows in {} by {} (unique)", table_name_str, unique_cols.join(", ")),
                    "arguments": update_args,
                    "result_type": {
                        "type": "array",
                        "element_type": {
                            "type": "named",
                            "name": table_name_str
                        }
                    }
                }));

                // DELETE procedure by UNIQUE columns
                ndc_procedures.push(json!({
                    "name": format!("delete_{}_by_{}", table_name_str, proc_suffix),
                    "description": format!("Delete a row from {} by {} (unique)", table_name_str, unique_cols.join(", ")),
                    "arguments": delete_args,
                    "result_type": {
                        "type": "nullable",
                        "underlying_type": {
                            "type": "named",
                            "name": table_name_str
                        }
                    }
                }));
            }
        }
    }

    tracing::info!(
        "Built COMPLETE schema: {} scalar types, {} object types, {} collections, {} procedures",
        ndc_scalar_types.len(),
        ndc_object_types.len(),
        ndc_collections.len(),
        ndc_procedures.len()
    );

    // Add DataConnectorLink with COMPLETE schema including mutations and subscriptions
    // Structure follows VersionedSchemaAndCapabilities::V02
    objects.push(json!({
        "kind": "DataConnectorLink",
        "version": "v1",
        "definition": {
            "name": "postgres",
            "url": {
                "singleUrl": {
                    "value": "http://postgres:8080"
                }
            },
            "schema": {
                "version": "v0.2",
                "schema": {
                    "scalar_types": ndc_scalar_types,
                    "object_types": ndc_object_types,
                    "collections": ndc_collections,
                    "functions": [],
                    "procedures": ndc_procedures
                },
                "capabilities": {
                    "version": "0.2.0",
                    "capabilities": {
                        "query": {
                            "variables": {},
                            "nested_fields": {},
                            "aggregates": {}
                        },
                        "mutation": {
                            "transactional": {}
                        },
                        "relationships": {
                            "relation_comparisons": {},
                            "order_by_aggregate": {}
                        }
                    }
                }
            }
        }
    }));

    // Add ScalarTypes, DataConnectorScalarRepresentation, and BooleanExpressionType for each scalar
    // IMPORTANT: Generate BooleanExpressionType for scalars BEFORE using them in object comparableFields
    tracing::info!("Generating {} unique scalar types: {:?}", used_scalar_types.len(), used_scalar_types);

    // First collect unique GraphQL scalar types to avoid duplicates (varchar/text/bpchar all map to String)
    let mut graphql_scalar_types_generated: HashSet<String> = HashSet::new();
    let mut bool_exp_generated: HashSet<String> = HashSet::new();
    let mut aggregate_exp_generated: HashSet<String> = HashSet::new();

    for db_scalar_type in &used_scalar_types {
        // Map database scalar type to GraphQL scalar type
        // For aggregation, we need unique names per DB type to have correct mappings
        let graphql_scalar_type = match db_scalar_type.as_str() {
            "varchar" => "Varchar".to_string(),
            "text" => "Text".to_string(),
            "char" => "Char".to_string(),
            "bpchar" => "Bpchar".to_string(),
            "int2" => "Int2".to_string(),
            "int4" => "Int4".to_string(),
            "int8" => "Int8".to_string(),
            "bool" => "Boolean".to_string(),
            "float4" => "Float4".to_string(),
            "float8" => "Float8".to_string(),
            "numeric" => "Numeric".to_string(),
            "money" => "Money".to_string(),
            "timestamptz" => "Timestamptz".to_string(),
            "timestamp" => "Timestamp".to_string(),
            "date" => "Date".to_string(),
            "time" => "Time".to_string(),
            "timetz" => "Timetz".to_string(),
            "uuid" => "Uuid".to_string(),
            "json" => "Json".to_string(),
            "jsonb" => "Jsonb".to_string(),
            "bytea" => "Bytea".to_string(),
            "tsvector" => "Tsvector".to_string(),
            "ltree" => "Ltree".to_string(),
            _ => to_pascal_case(db_scalar_type.as_str())
        };

        // ScalarType definition - generate once per unique GraphQL type
        if graphql_scalar_types_generated.insert(graphql_scalar_type.clone()) {
            objects.push(json!({
                "kind": "ScalarType",
                "version": "v1",
                "definition": {
                    "name": graphql_scalar_type,
                    "graphql": {
                        "typeName": graphql_scalar_type
                    }
                }
            }));
        }

        // Generate BooleanExpressionType using GraphQL type name (StringBoolExp not varcharBoolExp)
        // Only generate once per unique GraphQL type (varchar/text/bpchar all share StringBoolExp)
        let bool_exp_name = format!("{}BoolExp", graphql_scalar_type);
        if bool_exp_generated.insert(graphql_scalar_type.clone()) {
            objects.push(json!({
                "kind": "BooleanExpressionType",
                "version": "v1",
                "definition": {
                    "name": &bool_exp_name,
                    "operand": {
                        "scalar": {
                            "type": graphql_scalar_type,
                            "comparisonOperators": [
                                {"name": "_eq", "argumentType": format!("{}!", graphql_scalar_type)},
                                {"name": "_neq", "argumentType": format!("{}!", graphql_scalar_type)},
                                {"name": "_gt", "argumentType": format!("{}!", graphql_scalar_type)},
                                {"name": "_gte", "argumentType": format!("{}!", graphql_scalar_type)},
                                {"name": "_lt", "argumentType": format!("{}!", graphql_scalar_type)},
                                {"name": "_lte", "argumentType": format!("{}!", graphql_scalar_type)},
                                {"name": "_in", "argumentType": format!("[{}!]!", graphql_scalar_type)},
                                {"name": "_nin", "argumentType": format!("[{}!]!", graphql_scalar_type)},
                                {"name": "_like", "argumentType": format!("{}!", graphql_scalar_type)},
                                {"name": "_nlike", "argumentType": format!("{}!", graphql_scalar_type)},
                                {"name": "_ilike", "argumentType": format!("{}!", graphql_scalar_type)},
                                {"name": "_nilike", "argumentType": format!("{}!", graphql_scalar_type)},
                                {"name": "_regex", "argumentType": format!("{}!", graphql_scalar_type)},
                                {"name": "_nregex", "argumentType": format!("{}!", graphql_scalar_type)},
                                {"name": "_iregex", "argumentType": format!("{}!", graphql_scalar_type)},
                                {"name": "_niregex", "argumentType": format!("{}!", graphql_scalar_type)},
                                {"name": "starts_with", "argumentType": format!("{}!", graphql_scalar_type)}
                            ],
                            "dataConnectorOperatorMapping": [
                                {
                                    "dataConnectorName": "postgres",
                                    "dataConnectorScalarType": db_scalar_type,
                                    "operatorMapping": {}
                                }
                            ]
                        }
                    },
                    "logicalOperators": {"enable": true},
                    "isNull": {"enable": true},
                    "graphql": {
                        "typeName": &bool_exp_name
                    }
                }
            }));
        }

        // Generate AggregateExpression for ALL scalar types
        // Numeric types: sum, avg, min, max, stddev, variance, etc.
        // Non-numeric types: only min, max (plus _count and _count_distinct which are always available)
        let is_numeric_scalar = matches!(graphql_scalar_type.as_str(),
            "Int2" | "Int4" | "Int8" | "Float4" | "Float8" | "Numeric"
        );

        let aggregate_exp_name = format!("{}AggregateExp", graphql_scalar_type);
        if aggregate_exp_generated.insert(graphql_scalar_type.clone()) {
            let (aggregation_functions, function_mapping) = if is_numeric_scalar {
                // Numeric types: full aggregation support
                (
                    json!([
                        {"name": "sum", "returnType": format!("{}!", graphql_scalar_type)},
                        {"name": "avg", "returnType": format!("{}!", graphql_scalar_type)},
                        {"name": "min", "returnType": format!("{}!", graphql_scalar_type)},
                        {"name": "max", "returnType": format!("{}!", graphql_scalar_type)},
                        {"name": "stddev", "returnType": format!("{}!", graphql_scalar_type)},
                        {"name": "stddev_pop", "returnType": format!("{}!", graphql_scalar_type)},
                        {"name": "stddev_samp", "returnType": format!("{}!", graphql_scalar_type)},
                        {"name": "var_pop", "returnType": format!("{}!", graphql_scalar_type)},
                        {"name": "var_samp", "returnType": format!("{}!", graphql_scalar_type)},
                        {"name": "variance", "returnType": format!("{}!", graphql_scalar_type)}
                    ]),
                    json!({
                        "sum": {"name": "sum"},
                        "avg": {"name": "avg"},
                        "min": {"name": "min"},
                        "max": {"name": "max"},
                        "stddev": {"name": "stddev"},
                        "stddev_pop": {"name": "stddev_pop"},
                        "stddev_samp": {"name": "stddev_samp"},
                        "var_pop": {"name": "var_pop"},
                        "var_samp": {"name": "var_samp"},
                        "variance": {"name": "variance"},
                        "count_distinct": {"name": "count_distinct"}
                    })
                )
            } else {
                // Non-numeric types: only min, max, count_distinct
                (
                    json!([
                        {"name": "min", "returnType": format!("{}!", graphql_scalar_type)},
                        {"name": "max", "returnType": format!("{}!", graphql_scalar_type)}
                    ]),
                    json!({
                        "min": {"name": "min"},
                        "max": {"name": "max"},
                        "count_distinct": {"name": "count_distinct"}
                    })
                )
            };

            objects.push(json!({
                "kind": "AggregateExpression",
                "version": "v1",
                "definition": {
                    "name": &aggregate_exp_name,
                    "operand": {
                        "scalar": {
                            "aggregatedType": graphql_scalar_type,
                            "aggregationFunctions": aggregation_functions,
                            "dataConnectorAggregationFunctionMapping": [
                                {
                                    "dataConnectorName": "postgres",
                                    "dataConnectorScalarType": db_scalar_type,
                                    "functionMapping": function_mapping
                                }
                            ]
                        }
                    },
                    "count": {
                        "enable": true
                    },
                    "countDistinct": {
                        "enable": true
                    },
                    "graphql": {
                        "selectTypeName": format!("{}AggregateSelection", graphql_scalar_type)
                    }
                }
            }));
        }

        // DataConnectorScalarRepresentation - note the DIFFERENT name than BoolExp
        let comparison_exp_name = format!("{}ComparisonExp", db_scalar_type);
        objects.push(json!({
            "kind": "DataConnectorScalarRepresentation",
            "version": "v1",
            "definition": {
                "dataConnectorName": "postgres",
                "dataConnectorScalarType": db_scalar_type,
                "representation": graphql_scalar_type,
                "graphql": {
                    "comparisonExpressionTypeName": comparison_exp_name
                }
            }
        }));
    }

    // Generate Scalar OrderByExpressions for all scalar types used
    // These MUST be generated BEFORE Object OrderByExpressions so they can be referenced
    tracing::info!("Generating Scalar OrderByExpressions for {} unique scalar types", used_scalar_types.len());
    let mut scalar_order_by_generated: HashSet<String> = HashSet::new();
    for db_scalar_type in &used_scalar_types {
        // Map database scalar type to GraphQL scalar type - MUST match scalar generation mapping
        let graphql_scalar = match db_scalar_type.as_str() {
            "varchar" => "Varchar".to_string(),
            "text" => "Text".to_string(),
            "char" => "Char".to_string(),
            "bpchar" => "Bpchar".to_string(),
            "int2" => "Int2".to_string(),
            "int4" => "Int4".to_string(),
            "int8" => "Int8".to_string(),
            "bool" => "Boolean".to_string(),
            "float4" => "Float4".to_string(),
            "float8" => "Float8".to_string(),
            "numeric" => "Numeric".to_string(),
            "money" => "Money".to_string(),
            "timestamptz" => "Timestamptz".to_string(),
            "timestamp" => "Timestamp".to_string(),
            "date" => "Date".to_string(),
            "time" => "Time".to_string(),
            "timetz" => "Timetz".to_string(),
            "uuid" => "Uuid".to_string(),
            "json" => "Json".to_string(),
            "jsonb" => "Jsonb".to_string(),
            "bytea" => "Bytea".to_string(),
            "tsvector" => "Tsvector".to_string(),
            "ltree" => "Ltree".to_string(),
            _ => to_pascal_case(db_scalar_type.as_str())
        };

        // Only generate once per unique GraphQL scalar type
        if scalar_order_by_generated.insert(graphql_scalar.clone()) {
            let scalar_order_by_name = format!("{}OrderBy", graphql_scalar);
            objects.push(json!({
                "kind": "OrderByExpression",
                "version": "v1",
                "definition": {
                    "name": &scalar_order_by_name,
                    "operand": {
                        "scalar": {
                            "orderedType": graphql_scalar,
                            "enableOrderByDirections": {
                                "enableAll": true
                            }
                        }
                    },
                    "graphql": {
                        "expressionTypeName": &scalar_order_by_name
                    }
                }
            }));
        }
    }
    tracing::info!("✅ Generated {} Scalar OrderByExpressions", scalar_order_by_generated.len());

    // Build a set of processed table names (in PascalCase) to filter relationships
    // This is used when generating comparableRelationships to ensure we only reference
    // tables that have corresponding BooleanExpressionTypes
    let processed_type_names: HashSet<String> = tables_to_process
        .iter()
        .map(|(name, _)| to_graphql_type_name(name.as_str()))
        .collect();

    tracing::info!("Processed type names for relationship filtering: {} types", processed_type_names.len());

    // ObjectTypes, Models, Permissions
    for (table_name, table_info) in tables_to_process.iter() {
        let table_name_str = table_name.as_str();
        let type_name = to_graphql_type_name(table_name_str);

        let mut fields = Vec::new();
        for (col_name, col_info) in &table_info.columns {
            let nullable = match col_info.nullable {
                ndc_postgres_configuration::version4::metadata::Nullable::NonNullable => "!",
                ndc_postgres_configuration::version4::metadata::Nullable::Nullable => "",
            };

            let field_type = match &col_info.r#type {
                ndc_postgres_configuration::version4::metadata::Type::ScalarType(scalar) => {
                    // Map database scalar type to GraphQL scalar type - MUST match scalar generation mapping
                    let db_scalar = scalar.as_str();
                    let graphql_scalar = match db_scalar {
                        "varchar" => "Varchar",
                        "text" => "Text",
                        "char" => "Char",
                        "bpchar" => "Bpchar",
                        "int2" => "Int2",
                        "int4" => "Int4",
                        "int8" => "Int8",
                        "bool" => "Boolean",
                        "float4" => "Float4",
                        "float8" => "Float8",
                        "numeric" => "Numeric",
                        "money" => "Money",
                        "timestamptz" => "Timestamptz",
                        "timestamp" => "Timestamp",
                        "date" => "Date",
                        "time" => "Time",
                        "timetz" => "Timetz",
                        "uuid" => "Uuid",
                        "json" => "Json",
                        "jsonb" => "Jsonb",
                        "bytea" => "Bytea",
                        "tsvector" => "Tsvector",
                        "ltree" => "Ltree",
                        _ => &to_pascal_case(db_scalar)
                    };
                    format!("{}{}", graphql_scalar, nullable)
                }
                _ => format!("Varchar{}", nullable),  // Unknown types default to Varchar
            };

            // Convert snake_case column names to camelCase for GraphQL
            let graphql_field_name = to_camel_case(col_name.as_str());

            fields.push(json!({
                "name": graphql_field_name,
                "type": field_type
            }));
        }

        // ObjectType WITH dataConnectorTypeMapping (for output/queries)
        objects.push(json!({
            "kind": "ObjectType",
            "version": "v1",
            "definition": {
                "name": type_name,
                "graphql": {
                    "typeName": to_camel_case(&type_name)
                },
                "fields": fields.clone(),
                "dataConnectorTypeMapping": [
                    {
                        "dataConnectorName": "postgres",
                        "dataConnectorObjectType": table_name_str,
                        "fieldMapping": table_info.columns.iter().map(|(col_name, _)| {
                            // Map GraphQL camelCase field name to database snake_case column name
                            let graphql_field_name = to_camel_case(col_name.as_str());
                            (graphql_field_name, json!({
                                "column": {
                                    "name": col_name.as_str()
                                }
                            }))
                        }).collect::<serde_json::Map<String, serde_json::Value>>()
                    }
                ]
            }
        }));

        // Input ObjectType (for mutation arguments)
        // This ObjectType needs dataConnectorTypeMapping for engine to resolve field mappings during mutation execution
        let input_type_name = format!("{}Input", type_name);
        objects.push(json!({
            "kind": "ObjectType",
            "version": "v1",
            "definition": {
                "name": &input_type_name,
                "fields": fields.clone(),
                "graphql": {
                    "inputTypeName": to_camel_case(&input_type_name)
                },
                "dataConnectorTypeMapping": [
                    {
                        "dataConnectorName": "postgres",
                        "dataConnectorObjectType": table_name_str,
                        "fieldMapping": table_info.columns.iter().map(|(col_name, _)| {
                            // Map GraphQL camelCase field name to database snake_case column name
                            let graphql_field_name = to_camel_case(col_name.as_str());
                            (graphql_field_name, json!({
                                "column": {
                                    "name": col_name.as_str()
                                }
                            }))
                        }).collect::<serde_json::Map<String, serde_json::Value>>()
                    }
                ]
            }
        }));

        // TypePermissions for Input ObjectType
        objects.push(json!({
            "kind": "TypePermissions",
            "version": "v1",
            "definition": {
                "typeName": &input_type_name,
                "permissions": [{
                    "role": "admin",
                    "input": {
                        "fieldPresets": []
                    }
                }]
            }
        }));

        objects.push(json!({
            "kind": "TypePermissions",
            "version": "v1",
            "definition": {
                "typeName": type_name,
                "permissions": [{
                    "role": "admin",
                    "output": {
                        "allowedFields": table_info.columns.keys()
                            .map(|k| to_camel_case(k.as_str()))  // Convert to camelCase!
                            .collect::<Vec<_>>()
                    }
                }]
            }
        }));

        // Build comparableFields for BooleanExpressionType from all columns
        let comparable_fields: Vec<serde_json::Value> = table_info.columns.iter().map(|(col_name, col_info)| {
            // Get database scalar type for this column
            let db_scalar_type = match &col_info.r#type {
                ndc_postgres_configuration::version4::metadata::Type::ScalarType(scalar) => {
                    scalar.as_str()
                },
                _ => "varchar"
            };

            // Map database scalar type to GraphQL scalar type - MUST match scalar generation mapping
            let graphql_scalar_type = match db_scalar_type {
                "varchar" => "Varchar",
                "text" => "Text",
                "char" => "Char",
                "bpchar" => "Bpchar",
                "int2" => "Int2",
                "int4" => "Int4",
                "int8" => "Int8",
                "bool" => "Boolean",
                "float4" => "Float4",
                "float8" => "Float8",
                "numeric" => "Numeric",
                "money" => "Money",
                "timestamptz" => "Timestamptz",
                "timestamp" => "Timestamp",
                "date" => "Date",
                "time" => "Time",
                "timetz" => "Timetz",
                "uuid" => "Uuid",
                "json" => "Json",
                "jsonb" => "Jsonb",
                "bytea" => "Bytea",
                "tsvector" => "Tsvector",
                "ltree" => "Ltree",
                // For unknown types (enum, custom types), use PascalCase of the db type name
                _ => &to_pascal_case(db_scalar_type),
            };

            // Convert column name to camelCase for GraphQL field name
            let graphql_field_name = to_camel_case(col_name.as_str());

            json!({
                "fieldName": graphql_field_name,
                "booleanExpressionType": format!("{}BoolExp", graphql_scalar_type)
            })
        }).collect();

        // Build comparableRelationships from the unified relationship map
        // This map has the ACTUAL relationship names (with Snapshot/Base/Rel suffixes)
        let comparable_relationships: Vec<serde_json::Value> = relationship_map
            .get(table_name_str)
            .map(|rels| {
                rels.iter()
                    .map(|(rel_name, target_type)| {
                        json!({
                            "relationshipName": rel_name,
                            "booleanExpressionType": format!("{}BoolExp", target_type)
                        })
                    })
                    .collect()
            })
            .unwrap_or_else(Vec::new);

        objects.push(json!({
            "kind": "BooleanExpressionType",
            "version": "v1",
            "definition": {
                "name": format!("{}BoolExp", type_name),
                "operand": {
                    "object": {
                        "type": type_name,
                        "comparableFields": comparable_fields,
                        "comparableRelationships": comparable_relationships
                    }
                },
                "logicalOperators": { "enable": true },
                "isNull": { "enable": true },
                "graphql": {
                    "typeName": format!("{}BoolExp", type_name)
                }
            }
        }));

        // Build orderableFields for OrderByExpression (each field references a scalar OrderByExpression)
        let orderable_fields: Vec<serde_json::Value> = table_info.columns.iter().map(|(col_name, col_info)| {
            let graphql_field_name = to_camel_case(col_name.as_str());

            // Get the GraphQL scalar type for this column
            let db_scalar_type = match &col_info.r#type {
                ndc_postgres_configuration::version4::metadata::Type::ScalarType(scalar) => scalar.as_str(),
                _ => "varchar"
            };

            let graphql_scalar_type = match db_scalar_type {
                "varchar" => "Varchar",
                "text" => "Text",
                "char" => "Char",
                "bpchar" => "Bpchar",
                "int2" => "Int2",
                "int4" => "Int4",
                "int8" => "Int8",
                "bool" => "Boolean",
                "float4" => "Float4",
                "float8" => "Float8",
                "numeric" => "Numeric",
                "money" => "Money",
                "timestamptz" => "Timestamptz",
                "timestamp" => "Timestamp",
                "date" => "Date",
                "time" => "Time",
                "timetz" => "Timetz",
                "uuid" => "Uuid",
                "json" => "Json",
                "jsonb" => "Jsonb",
                "bytea" => "Bytea",
                "tsvector" => "Tsvector",
                "ltree" => "Ltree",
                // For unknown types (enum, custom types), use PascalCase of the db type name
                _ => &to_pascal_case(db_scalar_type),
            };

            // Reference the scalar OrderByExpression
            let scalar_order_by_name = format!("{}OrderBy", graphql_scalar_type);

            json!({
                "fieldName": graphql_field_name,
                "orderByExpression": scalar_order_by_name
            })
        }).collect();

        // OrderByExpression for this model - only generate if table has orderable fields
        let order_by_expression_name = format!("{}OrderBy", type_name);
        let has_orderable_fields = !orderable_fields.is_empty();

        if has_orderable_fields {
            tracing::info!("✅ Generating Object OrderByExpression {} with {} fields at object index {}",
                &order_by_expression_name, orderable_fields.len(), objects.len());
            objects.push(json!({
                "kind": "OrderByExpression",
                "version": "v1",
                "definition": {
                    "name": &order_by_expression_name,
                    "operand": {
                        "object": {
                            "orderedType": type_name,
                            "orderableFields": orderable_fields,
                            "orderableRelationships": []
                        }
                    },
                    "graphql": {
                        "expressionTypeName": &order_by_expression_name
                    }
                }
            }));
        } else {
            tracing::warn!("⚠️  Skipping OrderByExpression for {} - no orderable fields (would be at index {})",
                type_name, objects.len());
        }

        // Generate AggregateExpression for this model
        let aggregate_expression_name = format!("{}AggregateExp", type_name);

        // Build aggregatable fields - INCLUDE ALL FIELDS, not just numeric ones
        // Numeric fields get aggregateExpression reference, non-numeric fields appear without aggregation
        let aggregatable_fields: Vec<serde_json::Value> = table_info.columns.iter().filter_map(|(col_name, col_info)| {
            let db_scalar_type = match &col_info.r#type {
                ndc_postgres_configuration::version4::metadata::Type::ScalarType(scalar) => scalar.as_str(),
                _ => return None  // Skip non-scalar types
            };

            let graphql_field_name = to_camel_case(col_name.as_str());

            // Map database scalar type to GraphQL scalar type - MUST MATCH the mapping in scalar type generation
            let graphql_scalar_type_str = match db_scalar_type {
                "varchar" => "Varchar".to_string(),
                "text" => "Text".to_string(),
                "char" => "Char".to_string(),
                "bpchar" => "Bpchar".to_string(),
                "int2" => "Int2".to_string(),
                "int4" => "Int4".to_string(),
                "int8" => "Int8".to_string(),
                "bool" => "Boolean".to_string(),
                "float4" => "Float4".to_string(),
                "float8" => "Float8".to_string(),
                "numeric" => "Numeric".to_string(),
                "money" => "Money".to_string(),
                "timestamptz" => "Timestamptz".to_string(),
                "timestamp" => "Timestamp".to_string(),
                "date" => "Date".to_string(),
                "time" => "Time".to_string(),
                "timetz" => "Timetz".to_string(),
                "uuid" => "Uuid".to_string(),
                "json" => "Json".to_string(),
                "jsonb" => "Jsonb".to_string(),
                "bytea" => "Bytea".to_string(),
                "tsvector" => "Tsvector".to_string(),
                "ltree" => "Ltree".to_string(),
                _ => to_pascal_case(db_scalar_type)
            };

            let scalar_aggregate_exp = format!("{}AggregateExp", graphql_scalar_type_str);

            // ALL fields appear in aggregatableFields with their corresponding AggregateExpression
            Some(json!({
                "fieldName": graphql_field_name,
                "aggregateExpression": scalar_aggregate_exp
            }))
        }).collect();

        tracing::info!("✅ Generating AggregateExpression {} with {} aggregatable fields",
            &aggregate_expression_name, aggregatable_fields.len());

        objects.push(json!({
            "kind": "AggregateExpression",
            "version": "v1",
            "definition": {
                "name": &aggregate_expression_name,
                "operand": {
                    "object": {
                        "aggregatedType": type_name,
                        "aggregatableFields": aggregatable_fields
                    }
                },
                "count": {
                    "enable": true
                },
                "graphql": {
                    "selectTypeName": format!("{}AggregateSelection", type_name)
                }
            }
        }));

        // Generate GroupByExpression for this model
        let group_by_expression_name = format!("{}GroupByExp", type_name);

        // Build groupableFields - ALL fields can be used as GROUP BY keys
        let groupable_fields: Vec<serde_json::Value> = table_info.columns.iter().filter_map(|(col_name, col_info)| {
            let graphql_field_name = to_camel_case(col_name.as_str());

            // Get field type with nullability
            let nullable = match col_info.nullable {
                ndc_postgres_configuration::version4::metadata::Nullable::NonNullable => "!",
                ndc_postgres_configuration::version4::metadata::Nullable::Nullable => "",
            };
            let field_type = match &col_info.r#type {
                ndc_postgres_configuration::version4::metadata::Type::ScalarType(scalar) => {
                    let db_scalar = scalar.as_str();
                    let graphql_scalar = match db_scalar {
                        "varchar" => "Varchar",
                        "text" => "Text",
                        "char" => "Char",
                        "bpchar" => "Bpchar",
                        "int2" => "Int2",
                        "int4" => "Int4",
                        "int8" => "Int8",
                        "bool" => "Boolean",
                        "float4" => "Float4",
                        "float8" => "Float8",
                        "numeric" => "Numeric",
                        "money" => "Money",
                        "timestamptz" => "Timestamptz",
                        "timestamp" => "Timestamp",
                        "date" => "Date",
                        "time" => "Time",
                        "timetz" => "Timetz",
                        "uuid" => "Uuid",
                        "json" => "Json",
                        "jsonb" => "Jsonb",
                        "bytea" => "Bytea",
                        "tsvector" => "Tsvector",
                        "ltree" => "Ltree",
                        _ => &to_pascal_case(db_scalar)
                    };
                    format!("{}{}", graphql_scalar, nullable)
                }
                _ => format!("Varchar{}", nullable),
            };

            Some(json!({
                "fieldName": graphql_field_name,
                "fieldType": field_type
            }))
        }).collect();

        tracing::info!("✅ Generating GroupByExpression {} with {} groupable fields",
            &group_by_expression_name, groupable_fields.len());

        objects.push(json!({
            "kind": "GroupByExpression",
            "version": "v1",
            "definition": {
                "name": &group_by_expression_name,
                "operand": {
                    "object": {
                        "groupedType": type_name,
                        "groupableFields": groupable_fields,
                        "aggregateExpression": &aggregate_expression_name
                    }
                },
                "graphql": {
                    "selectTypeName": format!("{}GroupByResult", type_name),
                    "keysTypeName": format!("{}GroupByKeys", type_name),
                    "aggregatesInputTypeName": format!("{}GroupByAggregatesInput", type_name),
                    "havingInputTypeName": format!("{}GroupByHavingInput", type_name),
                    "orderByTypeName": format!("{}GroupByOrderBy", type_name)
                }
            }
        }));

        // Build selectUniques from uniqueness constraints (primary keys and unique constraints)
        let mut select_uniques = Vec::new();
        for (constraint_name, constraint_columns) in &table_info.uniqueness_constraints.0 {
            if !constraint_columns.0.is_empty() {
                // Convert column names to camelCase for GraphQL
                let unique_identifier: Vec<String> = constraint_columns
                    .0
                    .iter()
                    .map(|col| to_camel_case(col.as_str()))
                    .collect();

                // Generate query root field name
                let cols_vec: Vec<_> = constraint_columns.0.iter().collect();
                let query_root_field = if cols_vec.len() == 1 {
                    // Single field: modelNameByFieldName
                    format!("{}By{}", to_camel_case(table_name_str), to_pascal_case(cols_vec[0].as_str()))
                } else {
                    // Multiple fields: modelNameByField1AndField2
                    let fields_part = cols_vec
                        .iter()
                        .map(|col| to_pascal_case(col.as_str()))
                        .collect::<Vec<_>>()
                        .join("And");
                    format!("{}By{}", to_camel_case(table_name_str), fields_part)
                };

                select_uniques.push(json!({
                    "queryRootField": query_root_field,
                    "uniqueIdentifier": unique_identifier,
                    "description": format!("Select a unique {} by {}", type_name, constraint_columns.0.iter().map(|c| c.as_str()).collect::<Vec<_>>().join(", "))
                }));
            }
        }

        // Build aggregate query configuration
        let aggregate_expression_name = format!("{}AggregateExp", type_name);
        let aggregate_config = json!({
            "queryRootField": format!("{}Aggregate", to_camel_case(table_name_str)),
            "description": format!("Aggregate data for {}", type_name)
        });

        // Build groupBy query configuration
        let group_by_expression_name = format!("{}GroupByExp", type_name);
        let group_by_config = json!({
            "queryRootField": format!("{}GroupBy", to_camel_case(table_name_str)),
            "description": format!("Group and aggregate data for {}", type_name)
        });

        // Model WITH source - only add orderByExpression if table has orderable fields
        // Note: filterInputTypeName must be different from BooleanExpressionType's GraphQL typeName
        // to avoid "multiple graphql types found with the same name" error
        let mut model_def = json!({
            "name": type_name,
            "objectType": type_name,
            "source": {
                "dataConnectorName": "postgres",
                "collection": table_name_str
            },
            "filterExpressionType": format!("{}BoolExp", type_name),
            "aggregateExpression": &aggregate_expression_name,
            "groupByExpression": &group_by_expression_name,
            "graphql": {
                "selectUniques": select_uniques,
                "selectMany": {
                    "queryRootField": to_camel_case(table_name_str)
                },
                "filterInputTypeName": format!("{}FilterInput", type_name),
                "aggregate": aggregate_config,
                "groupBy": group_by_config
            }
        });

        // Add orderByExpression field (Model V2 uses this at definition level, not in graphql config)
        if has_orderable_fields {
            model_def.as_object_mut().unwrap().insert(
                "orderByExpression".to_string(),
                json!(&order_by_expression_name)
            );
            // Note: Model V2 does NOT have orderByExpressionType in graphql config
            // The orderByExpression is specified at the model definition level above
        }

        objects.push(json!({
            "kind": "Model",
            "version": "v2",
            "definition": model_def
        }));

        objects.push(json!({
            "kind": "ModelPermissions",
            "version": "v1",
            "definition": {
                "modelName": type_name,
                "permissions": [{
                    "role": "admin",
                    "select": { "filter": null }
                }]
            }
        }));
    }

    // Generate Commands (Mutations) for each table
    tracing::info!("Generating mutation commands for {} tables...", tables_to_process.len());
    let mut command_count = 0;

    // Collect all table names that exist in tables_to_process (for filtering relationships)
    let existing_table_names: std::collections::HashSet<String> = tables_to_process.iter()
        .map(|(name, _)| name.as_str().to_string())
        .collect();

    // Collect all table names that need response types (base tables + their snapshots)
    let mut tables_needing_response_types: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (table_name, _) in tables_to_process.iter() {
        let table_name_str = table_name.as_str();
        tables_needing_response_types.insert(table_name_str.to_string());

        // For non-Snapshot tables, also add their Snapshot equivalent
        if !table_name_str.ends_with("Snap") && !table_name_str.ends_with("_Snapshot") {
            let snapshot_name = format!("{}Snap", table_name_str);
            tables_needing_response_types.insert(snapshot_name);
        }
    }

    // Generate response types for all tables (including Snapshots that may not be in tables_to_process)
    for table_name_str in &tables_needing_response_types {
        let type_name = to_graphql_type_name(table_name_str);

        // Generate wrapper response types for mutations
        let insert_response_type = format!("Insert{}Response", type_name);
        let update_response_type = format!("Update{}Response", type_name);
        let delete_response_type = format!("Delete{}Response", type_name);

        // INSERT Response wrapper type
        objects.push(json!({
            "kind": "ObjectType",
            "version": "v1",
            "definition": {
                "name": &insert_response_type,
                "fields": [
                    {
                        "name": "returning",
                        "type": format!("[{}!]!", type_name)
                    },
                    {
                        "name": "affectedRows",
                        "type": "Int!"
                    }
                ],
                "graphql": {
                    "typeName": &insert_response_type
                }
            }
        }));

        // UPDATE Response wrapper type
        objects.push(json!({
            "kind": "ObjectType",
            "version": "v1",
            "definition": {
                "name": &update_response_type,
                "fields": [
                    {
                        "name": "returning",
                        "type": format!("[{}!]!", type_name)
                    },
                    {
                        "name": "affectedRows",
                        "type": "Int!"
                    }
                ],
                "graphql": {
                    "typeName": &update_response_type
                }
            }
        }));

        // DELETE Response wrapper type
        objects.push(json!({
            "kind": "ObjectType",
            "version": "v1",
            "definition": {
                "name": &delete_response_type,
                "fields": [
                    {
                        "name": "returning",
                        "type": format!("[{}!]!", type_name)
                    },
                    {
                        "name": "affectedRows",
                        "type": "Int!"
                    }
                ],
                "graphql": {
                    "typeName": &delete_response_type
                }
            }
        }));
    }

    for (table_name, table_info) in tables_to_process.iter() {
        let table_name_str = table_name.as_str();
        let type_name = to_graphql_type_name(table_name_str);

        let insert_response_type = format!("Insert{}Response", type_name);
        let update_response_type = format!("Update{}Response", type_name);
        let delete_response_type = format!("Delete{}Response", type_name);

        // TypePermissions for INSERT Response wrapper type
        objects.push(json!({
            "kind": "TypePermissions",
            "version": "v1",
            "definition": {
                "typeName": &insert_response_type,
                "permissions": [{
                    "role": "admin",
                    "output": {
                        "allowedFields": ["returning", "affectedRows"]
                    }
                }]
            }
        }));

        // 1. INSERT Command
        // Note: Argument type uses "Input" suffix - OpenDD will automatically create GraphQL InputType from the base ObjectType
        objects.push(json!({
            "kind": "Command",
            "version": "v1",
            "definition": {
                "name": format!("Insert{}", type_name),
                "outputType": &insert_response_type,
                "arguments": [{
                    "name": "objects",
                    "type": format!("[{}Input!]!", type_name)
                }],
                "source": {
                    "dataConnectorName": "postgres",
                    "dataConnectorCommand": {
                        "procedure": format!("insert_{}", table_name_str)
                    }
                },
                "graphql": {
                    "rootFieldName": format!("insert{}", type_name),
                    "rootFieldKind": "Mutation"
                }
            }
        }));

        objects.push(json!({
            "kind": "CommandPermissions",
            "version": "v1",
            "definition": {
                "commandName": format!("Insert{}", type_name),
                "permissions": [{
                    "role": "admin",
                    "allowExecution": true
                }]
            }
        }));

        command_count += 1;

        // 2. UPDATE and DELETE Commands (only if table has primary key)
        if let Some(pk_col) = get_primary_key_column(table_info) {
            let pk_scalar_type = get_column_scalar_type(table_info, &pk_col);
            let pk_graphql_field = to_camel_case(&pk_col);

            // Determine argument names based on mutations_version (same logic as procedures)
            let (pk_arg_name, update_arg_name, pk_graphql_arg_name, update_graphql_arg_name) = match full_config.mutations_version {
                Some(MutationsVersion::V2) => {
                    // v2: use key_ prefix for pk and update_columns for update data
                    (
                        format!("key_{}", pk_col),              // procedure arg name
                        "update_columns".to_string(),           // procedure arg name
                        format!("key{}", to_pascal_case(&pk_col)), // GraphQL arg name (camelCase)
                        "updateColumns".to_string(),            // GraphQL arg name (camelCase)
                    )
                },
                _ => {
                    // v1 or None: use plain pk name and _set
                    (
                        pk_col.clone(),
                        "_set".to_string(),
                        pk_graphql_field.clone(),
                        "_set".to_string(),
                    )
                }
            };

            // TypePermissions for UPDATE Response wrapper type
            objects.push(json!({
                "kind": "TypePermissions",
                "version": "v1",
                "definition": {
                    "typeName": &update_response_type,
                    "permissions": [{
                        "role": "admin",
                        "output": {
                            "allowedFields": ["returning", "affectedRows"]
                        }
                    }]
                }
            }));

            // UPDATE Command
            // Note: argument uses "Input" suffix - OpenDD will automatically create GraphQL InputType
            objects.push(json!({
                "kind": "Command",
                "version": "v1",
                "definition": {
                    "name": format!("Update{}", type_name),
                    "outputType": &update_response_type,
                    "arguments": [
                        {
                            "name": pk_graphql_arg_name.clone(),
                            "type": format!("{}!", pk_scalar_type)
                        },
                        {
                            "name": update_graphql_arg_name.clone(),
                            "type": format!("{}Input!", type_name)
                        }
                    ],
                    "source": {
                        "dataConnectorName": "postgres",
                        "dataConnectorCommand": {
                            "procedure": format!("update_{}_by_{}", table_name_str, pk_col)
                        },
                        "argumentMapping": {
                            pk_graphql_arg_name.clone(): pk_arg_name.clone(),
                            update_graphql_arg_name: update_arg_name
                        }
                    },
                    "graphql": {
                        "rootFieldName": format!("update{}By{}", type_name, to_pascal_case(&pk_col)),
                        "rootFieldKind": "Mutation"
                    }
                }
            }));

            objects.push(json!({
                "kind": "CommandPermissions",
                "version": "v1",
                "definition": {
                    "commandName": format!("Update{}", type_name),
                    "permissions": [{
                        "role": "admin",
                        "allowExecution": true
                    }]
                }
            }));

            command_count += 1;

            // TypePermissions for DELETE Response wrapper type
            objects.push(json!({
                "kind": "TypePermissions",
                "version": "v1",
                "definition": {
                    "typeName": &delete_response_type,
                    "permissions": [{
                        "role": "admin",
                        "output": {
                            "allowedFields": ["returning", "affectedRows"]
                        }
                    }]
                }
            }));

            // DELETE Command
            objects.push(json!({
                "kind": "Command",
                "version": "v1",
                "definition": {
                    "name": format!("Delete{}", type_name),
                    "outputType": &delete_response_type,
                    "arguments": [{
                        "name": pk_graphql_arg_name.clone(),
                        "type": format!("{}!", pk_scalar_type)
                    }],
                    "source": {
                        "dataConnectorName": "postgres",
                        "dataConnectorCommand": {
                            "procedure": format!("delete_{}_by_{}", table_name_str, pk_col)
                        },
                        "argumentMapping": {
                            pk_graphql_arg_name.clone(): pk_arg_name
                        }
                    },
                    "graphql": {
                        "rootFieldName": format!("delete{}By{}", type_name, to_pascal_case(&pk_col)),
                        "rootFieldKind": "Mutation"
                    }
                }
            }));

            objects.push(json!({
                "kind": "CommandPermissions",
                "version": "v1",
                "definition": {
                    "commandName": format!("Delete{}", type_name),
                    "permissions": [{
                        "role": "admin",
                        "allowExecution": true
                    }]
                }
            }));

            command_count += 1;
        }

        // 3. UPDATE and DELETE Commands for UNIQUE constraints (non-PK)
        // For Snapshot tables, use UNIQUE constraints from Base table (via HashMap, same as NDC procedures above)
        let constraints_for_commands = table_constraints_map.get(table_name_str)
            .map(|c| &c.0)
            .unwrap_or(&table_info.uniqueness_constraints.0);

        // Track processed column combinations to avoid duplicates (same as NDC procedures loop)
        let mut processed_cmd_col_combinations: std::collections::HashSet<String> = std::collections::HashSet::new();

        for (constraint_name, constraint) in constraints_for_commands {
            // Skip primary key constraint (already handled)
            let constraint_str = constraint_name.as_str();
            if constraint_str.contains("pkey") || constraint_str.contains("_pk") {
                continue;
            }

            if !constraint.0.is_empty() {
                let unique_cols: Vec<String> = constraint.0.iter()
                    .map(|col| col.as_str().to_string())
                    .collect();

                // Build key from sorted column names to detect duplicates
                let mut sorted_cols = unique_cols.clone();
                sorted_cols.sort();
                let col_key = sorted_cols.join(",");

                // Skip if already processed this column combination
                if processed_cmd_col_combinations.contains(&col_key) {
                    tracing::info!("  ⏭️  Skipping duplicate Command for columns: {}", col_key);
                    continue;
                }
                processed_cmd_col_combinations.insert(col_key);

                // Build suffix for Command names
                let pascal_suffix: Vec<String> = unique_cols.iter()
                    .map(|col| to_pascal_case(col))
                    .collect();
                let command_suffix = pascal_suffix.join("And");

                // Build procedure suffix (snake_case with _and_)
                let proc_suffix = unique_cols.join("_and_");

                // Build arguments arrays for Command
                let mut update_cmd_args = Vec::new();
                let mut delete_cmd_args = Vec::new();
                let mut arg_mapping_update = serde_json::Map::new();
                let mut arg_mapping_delete = serde_json::Map::new();

                for col in &unique_cols {
                    let col_type = get_column_scalar_type(table_info, col);
                    let camel_col = to_camel_case(col);

                    // GraphQL argument names (camelCase)
                    let graphql_arg = match full_config.mutations_version {
                        Some(MutationsVersion::V2) => format!("key{}", to_pascal_case(col)),
                        _ => camel_col.clone()
                    };

                    // Procedure argument names
                    let proc_arg = match full_config.mutations_version {
                        Some(MutationsVersion::V2) => format!("key_{}", col),
                        _ => col.to_string()
                    };

                    update_cmd_args.push(json!({
                        "name": graphql_arg.clone(),
                        "type": format!("{}!", col_type)
                    }));

                    delete_cmd_args.push(json!({
                        "name": graphql_arg.clone(),
                        "type": format!("{}!", col_type)
                    }));

                    arg_mapping_update.insert(graphql_arg.clone(), json!(proc_arg.clone()));
                    arg_mapping_delete.insert(graphql_arg, json!(proc_arg));
                }

                // Add update_columns argument for UPDATE
                let (update_graphql_arg, update_proc_arg) = match full_config.mutations_version {
                    Some(MutationsVersion::V2) => ("updateColumns", "update_columns"),
                    _ => ("_set", "_set")
                };

                update_cmd_args.push(json!({
                    "name": update_graphql_arg,
                    "type": format!("{}Input!", type_name)
                }));
                arg_mapping_update.insert(update_graphql_arg.to_string(), json!(update_proc_arg));

                // UPDATE Command for UNIQUE constraint
                let update_command_name = format!("Update{}By{}", type_name, command_suffix);
                tracing::info!("  📝 Generating UPDATE Command: {}", update_command_name);

                objects.push(json!({
                    "kind": "Command",
                    "version": "v1",
                    "definition": {
                        "name": update_command_name.clone(),
                        "outputType": &update_response_type,
                        "arguments": update_cmd_args,
                        "source": {
                            "dataConnectorName": "postgres",
                            "dataConnectorCommand": {
                                "procedure": format!("update_{}_by_{}", table_name_str, proc_suffix)
                            },
                            "argumentMapping": arg_mapping_update
                        },
                        "graphql": {
                            "rootFieldName": format!("update{}By{}", type_name, command_suffix),
                            "rootFieldKind": "Mutation"
                        }
                    }
                }));

                objects.push(json!({
                    "kind": "CommandPermissions",
                    "version": "v1",
                    "definition": {
                        "commandName": format!("Update{}By{}", type_name, command_suffix),
                        "permissions": [{
                            "role": "admin",
                            "allowExecution": true
                        }]
                    }
                }));

                command_count += 1;

                // DELETE Command for UNIQUE constraint
                objects.push(json!({
                    "kind": "Command",
                    "version": "v1",
                    "definition": {
                        "name": format!("Delete{}By{}", type_name, command_suffix),
                        "outputType": &delete_response_type,
                        "arguments": delete_cmd_args,
                        "source": {
                            "dataConnectorName": "postgres",
                            "dataConnectorCommand": {
                                "procedure": format!("delete_{}_by_{}", table_name_str, proc_suffix)
                            },
                            "argumentMapping": arg_mapping_delete
                        },
                        "graphql": {
                            "rootFieldName": format!("delete{}By{}", type_name, command_suffix),
                            "rootFieldKind": "Mutation"
                        }
                    }
                }));

                objects.push(json!({
                    "kind": "CommandPermissions",
                    "version": "v1",
                    "definition": {
                        "commandName": format!("Delete{}By{}", type_name, command_suffix),
                        "permissions": [{
                            "role": "admin",
                            "allowExecution": true
                        }]
                    }
                }));

                command_count += 1;
            }
        }
    }

    tracing::info!("✅ Generated {} mutation commands", command_count);

    // Generate Relationships from foreign keys
    tracing::info!("Generating {} relationships from foreign keys...", foreign_keys.len());

    let mut relationship_count = 0;

    // Build a map of table names to track which tables we're processing
    let table_names: HashSet<String> = tables_to_process
        .iter()
        .map(|(name, _)| name.as_str().to_string())
        .collect();

    // Build a map to check uniqueness constraints for each table
    let mut unique_columns: HashMap<String, HashSet<String>> = HashMap::new();
    for (table_name, table_info) in tables_to_process.iter() {
        let table_name_str = table_name.as_str().to_string();
        let mut unique_cols = HashSet::new();

        // Add columns from uniqueness constraints
        for (_, constraint) in &table_info.uniqueness_constraints.0 {
            // If constraint has only 1 column, that column is unique
            if constraint.0.len() == 1 {
                if let Some(col_name) = constraint.0.first() {
                    unique_cols.insert(col_name.as_str().to_string());
                }
            }
        }

        unique_columns.insert(table_name_str, unique_cols);
    }

    // Note: reverse_rels_created from loop 1 is reused here - do not redeclare
    // Note: used_relationship_names_map from loop 1 is reused here - do not redeclare
    // Note: actual_relationship_names already populated by loop 1 above - reuse it here

    // Build mapping from relationship name to FK details for object generation
    // This allows us to generate Relationship objects from actual_relationship_names (unique names)
    let mut rel_name_to_fk: HashMap<(String, String), &ForeignKeyRelationship> = HashMap::new();
    for fk in &foreign_keys {
        let fk_key = (fk.from_table.clone(), fk.to_table.clone(), fk.from_column.clone(), fk.to_column.clone());
        if let Some((rel_name, _)) = fk_to_relationship_name.get(&fk_key) {
            let key = (fk.from_table.clone(), rel_name.clone());
            // Store the FIRST FK that created this relationship name
            rel_name_to_fk.entry(key).or_insert(fk);

            // Debug: log Base→Snapshot FK mapping
            if fk.constraint_name.contains("_source_base_to_snapshot") || fk.constraint_name.contains("_target_base_to_snapshot") {
                tracing::info!("🗂️  rel_name_to_fk entry: ({}, {}) -> FK({}→{}, constraint: {})",
                    fk.from_table, rel_name, fk.from_table, fk.to_table, fk.constraint_name);
            }
        } else {
            // Debug: FK not in fk_to_relationship_name HashMap
            if fk.constraint_name.contains("_source_base_to_snapshot") || fk.constraint_name.contains("_target_base_to_snapshot") {
                tracing::warn!("⚠️  Base→Snapshot FK NOT in fk_to_relationship_name: {}→{} (constraint: {})",
                    fk.from_table, fk.to_table, fk.constraint_name);
            }
        }
    }

    // Build mapping for reverse relationships
    let mut reverse_rel_name_to_fk: HashMap<(String, String), &ForeignKeyRelationship> = HashMap::new();
    for fk in &foreign_keys {
        let fk_key = (fk.from_table.clone(), fk.to_table.clone(), fk.from_column.clone(), fk.to_column.clone());
        if let Some((_, Some(reverse_name))) = fk_to_relationship_name.get(&fk_key) {
            let key = (fk.to_table.clone(), reverse_name.clone());
            reverse_rel_name_to_fk.entry(key).or_insert(fk);
        }
    }

    // Check if the foreign key column is unique for each table (for reverse relationship type)
    let unique_columns_for_reverse: HashMap<String, HashSet<String>> = filtered_tables.iter()
        .map(|(table_name, table_info)| {
            let mut unique_cols = HashSet::new();
            for (_, constraint) in &table_info.uniqueness_constraints.0 {
                if constraint.0.len() == 1 {
                    if let Some(col_name) = constraint.0.first() {
                        unique_cols.insert(col_name.as_str().to_string());
                    }
                }
            }
            (table_name.as_str().to_string(), unique_cols)
        })
        .collect();

    // Generate Relationship objects from actual_relationship_names (unique names from loop 1)
    for (source_table, relationships) in &actual_relationship_names {
        let source_type_name = to_graphql_type_name(source_table);

        for (relationship_name, target_type_name) in relationships {
            // Lookup FK details from mapping
            let key = (source_table.clone(), relationship_name.clone());
            let fk_opt = rel_name_to_fk.get(&key).or_else(|| reverse_rel_name_to_fk.get(&key));

            if let Some(fk) = fk_opt {
                // Determine if this is a forward or reverse relationship
                let is_forward = fk.from_table == *source_table;

                if is_forward {
                    // Forward Relationship: source_table -> target_table
                    objects.push(json!({
                        "kind": "Relationship",
                        "version": "v1",
                        "definition": {
                            "name": relationship_name,
                            "sourceType": source_type_name.clone(),
                            "target": {
                                "model": {
                                    "name": target_type_name.clone(),
                                    "relationshipType": "Object"
                                }
                            },
                            "mapping": [
                                {
                                    "source": {
                                        "fieldPath": [
                                            {
                                                "fieldName": to_camel_case(&fk.from_column)
                                            }
                                        ]
                                    },
                                    "target": {
                                        "modelField": [
                                            {
                                                "fieldName": to_camel_case(&fk.to_column)
                                            }
                                        ]
                                    }
                                }
                            ]
                        }
                    }));

                    if fk.constraint_name.contains("snapshot_to_base") {
                        tracing::info!(
                            "   📝 Generated Snapshot→Base Relationship: {} (sourceType: {}) → {} (target: {})",
                            relationship_name, source_type_name, relationship_name, target_type_name
                        );
                    }
                } else {
                    // Reverse Relationship: target_table -> source_table
                    let is_unique_fk = unique_columns_for_reverse
                        .get(&fk.from_table)
                        .map(|cols| cols.contains(&fk.from_column))
                        .unwrap_or(false);
                    let reverse_relationship_type = if is_unique_fk { "Object" } else { "Array" };

                    objects.push(json!({
                        "kind": "Relationship",
                        "version": "v1",
                        "definition": {
                            "name": relationship_name,
                            "sourceType": source_type_name.clone(),
                            "target": {
                                "model": {
                                    "name": target_type_name.clone(),
                                    "relationshipType": reverse_relationship_type
                                }
                            },
                            "mapping": [
                                {
                                    "source": {
                                        "fieldPath": [
                                            {
                                                "fieldName": to_camel_case(&fk.to_column)
                                            }
                                        ]
                                    },
                                    "target": {
                                        "modelField": [
                                            {
                                                "fieldName": to_camel_case(&fk.from_column)
                                            }
                                        ]
                                    }
                                }
                            ]
                        }
                    }));
                }
                relationship_count += 1;
            } else {
                tracing::warn!(
                    "⚠️  No FK found for relationship '{}' on table '{}' -> skipping object generation",
                    relationship_name, source_table
                );
            }
        }
    }

    tracing::info!("✅ Generated {} relationship objects", relationship_count);

    // Add GraphqlConfig for Query, Mutation, and Subscription support
    objects.push(json!({
        "kind": "GraphqlConfig",
        "version": "v1",
        "definition": {
            "query": {
                "rootOperationTypeName": "Query",
                "argumentsInput": {
                    "fieldName": "args"
                },
                "limitInput": {
                    "fieldName": "limit"
                },
                "offsetInput": {
                    "fieldName": "offset"
                },
                "filterInput": {
                    "fieldName": "where",
                    "operatorNames": {
                        "and": "_and",
                        "or": "_or",
                        "not": "_not",
                        "isNull": "_is_null"
                    }
                },
                "orderByInput": {
                    "fieldName": "order_by",
                    "enumTypeNames": [{
                        "typeName": "OrderBy",
                        "directions": ["Asc", "Desc"]
                    }],
                    "enumDirectionValues": {
                        "asc": "Asc",
                        "desc": "Desc"
                    }
                },
                "aggregate": {
                    "filterInputFieldName": "filter_input",
                    "countFieldName": "_count",
                    "countDistinctFieldName": "_count_distinct"
                },
                "groupBy": {
                    "keysArgumentName": "keys",
                    "filterArgumentName": "filter_input",
                    "havingArgumentName": "having",
                    "orderByArgumentName": "orderBy",
                    "limitArgumentName": "limit",
                    "offsetArgumentName": "offset"
                }
            },
            "mutation": {
                "rootOperationTypeName": "Mutation"
            },
            "subscription": {
                "rootOperationTypeName": "Subscription"
            }
        }
    }));

    tracing::info!("✅ Added GraphqlConfig with Query, Mutation, and Subscription support");

    // Debug: Count objects by kind
    let mut object_counts = std::collections::HashMap::new();
    for obj in &objects {
        if let Some(kind) = obj.get("kind").and_then(|k| k.as_str()) {
            *object_counts.entry(kind).or_insert(0) += 1;
        }
    }
    tracing::info!("📊 Generated {} total objects:", objects.len());
    for (kind, count) in &object_counts {
        tracing::info!("   - {}: {}", kind, count);
    }

    let metadata = json!({
        "version": "v2",
        "flags": {
            "require_graphql_config": false,
            "require_valid_ndc_v01_version": false,
            "allow_partial_supergraph": true,
            "allow_boolean_expression_fields_without_graphql": true,
            "logical_operators_in_scalar_boolean_expressions": true
        },
        "subgraphs": [{
            "name": "app",
            "objects": objects
        }]
    });

    // Debug: Log object 71 specifically to identify the issue
    if objects.len() > 71 {
        if let Some(obj_71) = objects.get(71) {
            eprintln!("🔍 DEBUG - Object 71 (causing error): {}", serde_json::to_string_pretty(obj_71).unwrap_or_else(|_| "Failed to serialize".to_string()));
            tracing::warn!("🔍 DEBUG - Object 71 kind: {:?}", obj_71.get("kind"));
        }
    }

    // Debug: Save full metadata even if validation will fail
    let metadata_debug_path = PathBuf::from("/tmp/metadata-debug.json");
    tokio::fs::write(&metadata_debug_path, serde_json::to_string_pretty(&metadata)?).await?;
    eprintln!("📝 Full metadata written to: {:?}", metadata_debug_path);

    let metadata_str = serde_json::to_string_pretty(&metadata)?;

    // Optionally write to file for debugging/backup
    let metadata_path = PathBuf::from(output_dir).join("metadata.json");
    tokio::fs::write(&metadata_path, &metadata_str).await?;
    tracing::info!("Metadata also written to file: {:?}", metadata_path);

    tracing::info!("✅ Metadata JSON generated ({} tables)", tables_to_process.len());
    Ok(metadata_str)
}

// Helper: Map TypeRepresentation from ndc_postgres_configuration to NDC JSON
fn map_type_representation_from_ndc_config(
    type_rep: &ndc_postgres_configuration::version4::metadata::TypeRepresentation,
) -> serde_json::Value {
    use ndc_postgres_configuration::version4::metadata::TypeRepresentation;
    use serde_json::json;

    match type_rep {
        TypeRepresentation::Boolean => json!({"type": "boolean"}),
        TypeRepresentation::String => json!({"type": "string"}),
        TypeRepresentation::Float32 => json!({"type": "float32"}),
        TypeRepresentation::Float64 => json!({"type": "float64"}),
        TypeRepresentation::Int16 => json!({"type": "int16"}),
        TypeRepresentation::Int32 => json!({"type": "int32"}),
        TypeRepresentation::Int64 => json!({"type": "json"}),
        TypeRepresentation::Int64AsString => json!({"type": "int64"}),
        TypeRepresentation::BigDecimal => json!({"type": "json"}),
        TypeRepresentation::BigDecimalAsString => json!({"type": "bigdecimal"}),
        TypeRepresentation::Number => json!({"type": "json"}),
        TypeRepresentation::Integer => json!({"type": "int32"}),
        TypeRepresentation::Timestamp => json!({"type": "timestamp"}),
        TypeRepresentation::Timestamptz => json!({"type": "timestamptz"}),
        TypeRepresentation::Time => json!({"type": "string"}),
        TypeRepresentation::Timetz => json!({"type": "string"}),
        TypeRepresentation::Date => json!({"type": "date"}),
        TypeRepresentation::Geometry => json!({"type": "geometry"}),
        TypeRepresentation::Geography => json!({"type": "geography"}),
        TypeRepresentation::UUID => json!({"type": "uuid"}),
        TypeRepresentation::Json => json!({"type": "json"}),
        TypeRepresentation::Enum(variants) => json!({
            "type": "enum",
            "one_of": variants
        }),
    }
}

// Helper: Convert column info to NDC type format
fn column_to_ndc_type(
    col_info: &ndc_postgres_configuration::version4::metadata::ColumnInfo,
) -> serde_json::Value {
    use serde_json::json;

    let base_type = match &col_info.r#type {
        ndc_postgres_configuration::version4::metadata::Type::ScalarType(scalar) => {
            json!({"type": "named", "name": scalar.as_str()})
        }
        _ => json!({"type": "named", "name": "text"}),
    };

    match col_info.nullable {
        ndc_postgres_configuration::version4::metadata::Nullable::NonNullable => base_type,
        ndc_postgres_configuration::version4::metadata::Nullable::Nullable => {
            json!({"type": "nullable", "underlying_type": base_type})
        }
    }
}

fn to_pascal_case(s: &str) -> String {
    s.split('_')
        .map(|word| {
            if word.is_empty() {
                return String::new();
            }
            // Check if word is all uppercase (e.g., DLC, KCHTDB)
            let is_all_caps = word.chars().all(|c| c.is_uppercase() || !c.is_alphabetic());

            if is_all_caps && word.len() > 1 {
                // Convert all-caps word: only first char uppercase, rest lowercase
                let mut chars = word.chars();
                let first = chars.next().unwrap();
                let rest: String = chars.map(|c| c.to_lowercase().to_string()).collect();
                format!("{}{}", first.to_uppercase(), rest)
            } else {
                // Regular word: uppercase first char, keep rest as-is
                let mut chars = word.chars();
                match chars.next() {
                    None => String::new(),
                    Some(first) => first.to_uppercase().chain(chars).collect(),
                }
            }
        })
        .collect()
}

fn to_graphql_type_name(s: &str) -> String {
    let pascal = to_pascal_case(s);
    // Lowercase first character for GraphQL type names
    let mut chars = pascal.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => first.to_lowercase().chain(chars).collect(),
    }
}

fn to_camel_case(s: &str) -> String {
    // Use to_graphql_type_name which already normalizes all-caps and lowercases first char
    to_graphql_type_name(s)
}

fn pluralize(s: &str) -> String {
    // Simple pluralization rules
    if s.ends_with('s') || s.ends_with('x') || s.ends_with('z') || s.ends_with("ch") || s.ends_with("sh") {
        format!("{}es", s)
    } else if s.ends_with('y') && !s.ends_with("ay") && !s.ends_with("ey") && !s.ends_with("iy") && !s.ends_with("oy") && !s.ends_with("uy") {
        format!("{}ies", &s[..s.len() - 1])
    } else {
        format!("{}s", s)
    }
}

fn mask_connection_uri(uri: &str) -> String {
    if let Some(at_pos) = uri.rfind('@') {
        if let Some(colon_pos) = uri[..at_pos].rfind(':') {
            return format!("{}:****{}", &uri[..colon_pos], &uri[at_pos..]);
        }
    }
    uri.to_string()
}

// Helper: Get primary key column from table info
fn get_primary_key_column(
    table_info: &ndc_postgres_configuration::version4::metadata::TableInfo,
) -> Option<String> {
    // Find constraint containing "pkey" or "pk" in name
    for (constraint_name, constraint) in &table_info.uniqueness_constraints.0 {
        let constraint_str = constraint_name.as_str();
        if constraint_str.contains("pkey") || constraint_str.contains("_pk") {
            if let Some(col) = constraint.0.first() {
                return Some(col.as_str().to_string());
            }
        }
    }
    // Fallback: return first column of first constraint
    table_info
        .uniqueness_constraints
        .0
        .values()
        .next()
        .and_then(|c| c.0.first())
        .map(|col| col.as_str().to_string())
}

// Helper: Get column scalar type
fn get_column_scalar_type(
    table_info: &ndc_postgres_configuration::version4::metadata::TableInfo,
    col_name: &str,
) -> String {
    for (name, col_info) in &table_info.columns {
        if name.as_str() == col_name {
            if let ndc_postgres_configuration::version4::metadata::Type::ScalarType(scalar) =
                &col_info.r#type
            {
                // Map database scalar type to GraphQL scalar type - MUST match scalar generation mapping
                let db_type = scalar.as_str();
                return match db_type {
                    "varchar" => "Varchar".to_string(),
                    "text" => "Text".to_string(),
                    "char" => "Char".to_string(),
                    "bpchar" => "Bpchar".to_string(),
                    "int2" => "Int2".to_string(),
                    "int4" => "Int4".to_string(),
                    "int8" => "Int8".to_string(),
                    "bool" => "Boolean".to_string(),
                    "float4" => "Float4".to_string(),
                    "float8" => "Float8".to_string(),
                    "numeric" => "Numeric".to_string(),
                    "money" => "Money".to_string(),
                    "timestamptz" => "Timestamptz".to_string(),
                    "timestamp" => "Timestamp".to_string(),
                    "date" => "Date".to_string(),
                    "time" => "Time".to_string(),
                    "timetz" => "Timetz".to_string(),
                    "uuid" => "Uuid".to_string(),
                    "json" => "Json".to_string(),
                    "jsonb" => "Jsonb".to_string(),
                    "bytea" => "Bytea".to_string(),
                    "tsvector" => "Tsvector".to_string(),
                    "ltree" => "Ltree".to_string(),
                    _ => to_pascal_case(db_type),
                };
            }
        }
    }
    "Varchar".to_string()
}

/// Query flex_models table to get list of allowed tables (base + snapshot variants)
async fn query_flex_models_tables(connection_uri: &str) -> anyhow::Result<Vec<String>> {
    use sqlx::postgres::PgPoolOptions;

    let pool = PgPoolOptions::new()
        .max_connections(5)
        .connect(connection_uri)
        .await?;

    let query = r#"
        SELECT DISTINCT
            COALESCE(m."schemaName", 'public') || '_' || m."tableName" as full_table_name
        FROM flexcore.flex_models m
        WHERE m."tableName" IS NOT NULL
          AND m."isEntity" = true
        ORDER BY full_table_name
    "#;

    let rows = sqlx::query_scalar::<_, String>(query)
        .fetch_all(&pool)
        .await?;

    // Add both base and _Snapshot variants
    let mut result = Vec::new();
    for base_table in rows {
        result.push(base_table.clone());
        result.push(format!("{}_Snapshot", base_table));
    }

    Ok(result)
}

/// Read native queries section from configuration.json (for preservation during introspection)
async fn read_native_queries_from_config(config_dir: &str) -> anyhow::Result<serde_json::Value> {
    let config_path = PathBuf::from(config_dir).join("configuration.json");

    if !config_path.exists() {
        return Ok(serde_json::json!({}));
    }

    let config_str = tokio::fs::read_to_string(&config_path)
        .await
        .map_err(|e| anyhow::anyhow!("Failed to read configuration.json: {}", e))?;

    let config_json: serde_json::Value = serde_json::from_str(&config_str)
        .map_err(|e| anyhow::anyhow!("Failed to parse configuration.json: {}", e))?;

    Ok(config_json
        .pointer("/metadata/nativeQueries")
        .cloned()
        .unwrap_or_else(|| serde_json::json!({})))
}

/// Restore native queries to configuration.json after introspection overwrites it
async fn restore_native_queries_to_config(
    config_dir: &str,
    native_queries: &serde_json::Value,
) -> anyhow::Result<()> {
    let config_path = PathBuf::from(config_dir).join("configuration.json");

    if !config_path.exists() {
        return Ok(());
    }

    let config_str = tokio::fs::read_to_string(&config_path)
        .await
        .map_err(|e| anyhow::anyhow!("Failed to read configuration.json: {}", e))?;

    let mut config_json: serde_json::Value = serde_json::from_str(&config_str)
        .map_err(|e| anyhow::anyhow!("Failed to parse configuration.json: {}", e))?;

    // Restore native queries to metadata section
    if let Some(metadata) = config_json.get_mut("metadata") {
        metadata["nativeQueries"] = native_queries.clone();
    } else {
        config_json["metadata"] = serde_json::json!({
            "nativeQueries": native_queries.clone()
        });
    }

    let updated_str = serde_json::to_string_pretty(&config_json)?;
    tokio::fs::write(&config_path, updated_str).await?;
    Ok(())
}

/// Load native queries from configuration.json metadata section (if exists)
async fn load_native_queries_from_config(
    config_dir: &str,
) -> anyhow::Result<Vec<NativeQueryEntry>> {
    let config_path = PathBuf::from(config_dir).join("configuration.json");

    if !config_path.exists() {
        tracing::info!("configuration.json not found at {:?}, skipping native queries merge", config_path);
        return Ok(Vec::new());
    }

    let config_str = tokio::fs::read_to_string(&config_path)
        .await
        .map_err(|e| anyhow::anyhow!("Failed to read configuration.json: {}", e))?;

    let config_json: serde_json::Value = serde_json::from_str(&config_str)
        .map_err(|e| anyhow::anyhow!("Failed to parse configuration.json: {}", e))?;

    let native_queries_obj = config_json
        .pointer("/metadata/nativeQueries")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();

    if native_queries_obj.is_empty() {
        tracing::info!("No native queries found in configuration.json");
        return Ok(Vec::new());
    }

    tracing::info!("Found {} native queries in configuration.json", native_queries_obj.len());

    let mut native_queries = Vec::new();

    for (qualified_name, query_data) in native_queries_obj.iter() {
        // Parse columns
        let mut columns = Vec::new();
        if let Some(cols) = query_data.get("columns").and_then(|v| v.as_object()) {
            for (col_name, col_info) in cols.iter() {
                let scalar_type = col_info
                    .get("type")
                    .and_then(|v| v.get("scalarType"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("varchar")
                    .to_string();

                let nullable = col_info
                    .get("nullable")
                    .and_then(|v| v.as_str())
                    .map(|s| s == "nullable")
                    .unwrap_or(true);

                columns.push(crate::routes::NativeQueryColumnInfo {
                    name: col_name.clone(),
                    scalar_type,
                    nullable,
                });
            }
        }

        // Parse arguments
        let mut arguments = Vec::new();
        if let Some(args) = query_data.get("arguments").and_then(|v| v.as_object()) {
            for (arg_name, arg_info) in args.iter() {
                let scalar_type = arg_info
                    .get("type")
                    .and_then(|v| v.get("scalarType"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("varchar")
                    .to_string();

                let nullable = arg_info
                    .get("nullable")
                    .and_then(|v| v.as_str())
                    .map(|s| s == "nullable")
                    .unwrap_or(false);

                arguments.push(crate::routes::NativeQueryColumnInfo {
                    name: arg_name.clone(),
                    scalar_type,
                    nullable,
                });
            }
        }

        let sql = query_data
            .get("sql")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        let description = query_data
            .get("description")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());

        native_queries.push(NativeQueryEntry {
            name: qualified_name.clone(),
            qualified_name: qualified_name.clone(),
            sql,
            columns,
            arguments,
            file: String::new(),
            description,
        });

        tracing::info!("✅ Loaded native query: {}", qualified_name);
    }

    Ok(native_queries)
}

/// Convert SQL scalar type to GraphQL type name for native query fields
fn scalar_to_graphql_type(scalar: &str) -> &'static str {
    match scalar {
        "int2" | "int4" | "int8" => "Int",
        "float4" | "float8" | "numeric" => "Float",
        "bool" => "Boolean",
        "uuid" => "Uuid",
        "timestamptz" => "Timestamptz",
        "timestamp" => "Timestamp",
        "date" => "Date",
        "jsonb" | "json" => "Json",
        _ => "String",
    }
}
