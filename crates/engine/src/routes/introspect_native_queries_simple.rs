use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::routes::introspect::{generate_complete_metadata, IntrospectRequest};
use crate::services::{
    database_detector::DatabaseType,
    native_query_parser::parse_native_query,
    sql_directory_scanner::{SqlDirectoryScanner, SqlFileInfo},
    sql_file_introspector::parse_sql_file,
};
use crate::EngineState;

#[derive(Debug, Deserialize)]
pub struct IntrospectNativeQueriesRequest {
    #[serde(default = "default_queries_dir")]
    pub base_directory: String,
}

fn default_queries_dir() -> String {
    "./queries".to_string()
}

#[derive(Debug, Serialize, Clone)]
pub struct NativeQueryColumnInfo {
    pub name: String,
    pub scalar_type: String,
    pub nullable: bool,
}

#[derive(Debug, Serialize, Clone)]
pub struct NativeQueryEntry {
    pub name: String,
    pub qualified_name: String,
    pub sql: String,
    pub columns: Vec<NativeQueryColumnInfo>,
    pub arguments: Vec<NativeQueryColumnInfo>,
    pub file: String,
    pub description: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct IntrospectNativeQueriesResponse {
    pub success: bool,
    pub detected_database: String,
    pub scanned_directory: String,
    pub scanned: usize,
    pub processed: usize,
    pub failed: usize,
    pub hot_reloaded: bool,
    pub results: Vec<FileIntrospectResult>,
}

#[derive(Debug, Serialize)]
pub struct FileIntrospectResult {
    pub file: String,
    pub name: String,
    pub qualified_name: String,
    pub status: String,
    pub columns_count: Option<usize>,
    pub arguments_count: Option<usize>,
    pub error: Option<String>,
}

pub async fn handle_introspect_native_queries(
    State(state): State<EngineState>,
    Json(request): Json<IntrospectNativeQueriesRequest>,
) -> Response {
    tracing::info!("🔍 Starting native query introspection...");

    let connection_uri = std::env::var("CONNECTION_URI")
        .or_else(|_| std::env::var("POSTGRES_DATABASE_URL"))
        .unwrap_or_else(|_| {
            "postgresql://flexos_admin:J9a322G340yLbPQ0iA@local.hasura.dev:5432/flexos".to_string()
        });

    // 1. Detect database type
    let database_type = match DatabaseType::from_connection_string(&connection_uri) {
        Ok(db) => db,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(IntrospectNativeQueriesResponse {
                    success: false,
                    detected_database: "unknown".to_string(),
                    scanned_directory: String::new(),
                    scanned: 0,
                    processed: 0,
                    failed: 0,
                    hot_reloaded: false,
                    results: vec![],
                }),
            )
                .into_response();
        }
    };

    tracing::info!("🗄️  Detected: {}", database_type.display_name());

    let base_dir = PathBuf::from(&request.base_directory);
    let scanner = SqlDirectoryScanner::new(base_dir, database_type);

    if !scanner.check_database_directory_exists() {
        return (
            StatusCode::NOT_FOUND,
            Json(IntrospectNativeQueriesResponse {
                success: false,
                detected_database: database_type.directory_name().to_string(),
                scanned_directory: scanner.get_database_directory().display().to_string(),
                scanned: 0,
                processed: 0,
                failed: 0,
                hot_reloaded: false,
                results: vec![],
            }),
        )
            .into_response();
    }

    // 2. Scan SQL files
    let sql_files = match scanner.scan().await {
        Ok(files) => files,
        Err(e) => {
            tracing::error!("Scan failed: {}", e);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(IntrospectNativeQueriesResponse {
                    success: false,
                    detected_database: database_type.directory_name().to_string(),
                    scanned_directory: scanner.get_database_directory().display().to_string(),
                    scanned: 0,
                    processed: 0,
                    failed: 0,
                    hot_reloaded: false,
                    results: vec![],
                }),
            )
                .into_response();
        }
    };

    tracing::info!("📂 Found {} SQL files", sql_files.len());

    // 3. Process each file: parse + validate against DB
    let mut results = Vec::new();
    let mut native_queries: Vec<NativeQueryEntry> = Vec::new();
    let mut processed = 0usize;
    let mut failed = 0usize;

    for file_info in &sql_files {
        match extract_native_query_metadata(&connection_uri, file_info).await {
            Ok(entry) => {
                processed += 1;
                results.push(FileIntrospectResult {
                    file: file_info.relative_path.display().to_string(),
                    name: file_info.get_query_name(),
                    qualified_name: entry.qualified_name.clone(),
                    status: "processed".to_string(),
                    columns_count: Some(entry.columns.len()),
                    arguments_count: Some(entry.arguments.len()),
                    error: None,
                });
                native_queries.push(entry);
            }
            Err(e) => {
                failed += 1;
                tracing::warn!("Failed {}: {}", file_info.path.display(), e);
                results.push(FileIntrospectResult {
                    file: file_info.relative_path.display().to_string(),
                    name: file_info.get_query_name(),
                    qualified_name: file_info.get_qualified_name(),
                    status: "error".to_string(),
                    columns_count: None,
                    arguments_count: None,
                    error: Some(e),
                });
            }
        }
    }

    tracing::info!(
        "✅ Extraction done: {} processed, {} failed",
        processed,
        failed
    );

    if native_queries.is_empty() {
        return (
            StatusCode::OK,
            Json(IntrospectNativeQueriesResponse {
                success: true,
                detected_database: database_type.directory_name().to_string(),
                scanned_directory: scanner.get_database_directory().display().to_string(),
                scanned: sql_files.len(),
                processed,
                failed,
                hot_reloaded: false,
                results,
            }),
        )
            .into_response();
    }

    // 4. Cache native queries in EngineState memory
    {
        let mut cache = state.native_queries_cache.write().await;
        *cache = native_queries.clone();
        tracing::info!("💾 Cached {} native queries in EngineState memory", native_queries.len());
    }

    // 5. Save native queries into configuration.json + hot-reload
    let hot_reloaded = match inject_and_reload(&state, &connection_uri, &native_queries).await {
        Ok(()) => {
            tracing::info!("🚀 Hot-reload complete — native queries are now in GraphQL schema!");
            true
        }
        Err(e) => {
            tracing::error!("Hot-reload failed: {}", e);
            false
        }
    };

    (
        StatusCode::OK,
        Json(IntrospectNativeQueriesResponse {
            success: true,
            detected_database: database_type.directory_name().to_string(),
            scanned_directory: scanner.get_database_directory().display().to_string(),
            scanned: sql_files.len(),
            processed,
            failed,
            hot_reloaded,
            results,
        }),
    )
        .into_response()
}

// ─── Extract full metadata for one SQL file ───────────────────────────────────

pub async fn extract_native_query_metadata(
    connection_uri: &str,
    file_info: &SqlFileInfo,
) -> Result<NativeQueryEntry, String> {
    let (sql, metadata) = parse_sql_file(&file_info.path)?;
    let parts = parse_native_query(&sql);
    let (prepared_sql, param_names) = parts.to_prepared_sql();

    let (columns, arguments) =
        describe_sql(connection_uri, &prepared_sql, &param_names).await?;

    Ok(NativeQueryEntry {
        name: file_info.get_query_name(),
        qualified_name: file_info.get_qualified_name(),
        sql,
        columns,
        arguments,
        file: file_info.relative_path.display().to_string(),
        description: metadata.description,
    })
}

async fn describe_sql(
    connection_uri: &str,
    prepared_sql: &str,
    param_names: &[String],
) -> Result<(Vec<NativeQueryColumnInfo>, Vec<NativeQueryColumnInfo>), String> {
    use sqlx::{Column, Connection, Executor, Row, TypeInfo};

    let mut conn = sqlx::postgres::PgConnection::connect(connection_uri)
        .await
        .map_err(|e| format!("Connection failed: {}", e))?;

    // Detect function call pattern: FROM function_name($N)
    let is_function_call = prepared_sql.contains("FROM") &&
                           prepared_sql.contains("(") &&
                           (prepared_sql.contains("$1") || prepared_sql.contains("$2"));

    if is_function_call {
        // Extract function name from SQL: FROM schema.function_name($1) or FROM function_name($1)
        let function_name = prepared_sql
            .split("FROM")
            .nth(1)
            .and_then(|s| s.trim().split('(').next())
            .map(|s| s.trim())
            .ok_or_else(|| "Could not parse function name from SQL".to_string())?;

        // Split schema.function_name or just function_name
        let parts: Vec<&str> = function_name.split('.').collect();
        let (schema, func_name) = if parts.len() == 2 {
            (parts[0], parts[1])
        } else {
            ("public", parts[0])
        };

        // Query pg_proc for function signature
        let query = "SELECT p.prorettype::regtype::text as return_type,
                            array_to_json(array_agg(pt.typname)) as param_types
                     FROM pg_proc p
                     JOIN pg_namespace n ON p.pronamespace = n.oid
                     LEFT JOIN pg_type pt ON pt.oid = ANY(p.proargtypes)
                     WHERE n.nspname = $1 AND p.proname = $2
                     GROUP BY p.prorettype";

        let row = sqlx::query(query)
            .bind(schema)
            .bind(func_name)
            .fetch_one(&mut conn)
            .await
            .map_err(|e| format!("Could not load function signature from pg_proc: {}", e))?;

        let return_type: String = row.try_get("return_type")
            .map_err(|e| format!("Could not get return_type: {}", e))?;

        // For SETOF functions, PostgreSQL returns single column named "result"
        let columns = vec![NativeQueryColumnInfo {
            name: "result".to_string(),
            scalar_type: map_pg_type(&return_type.replace("SETOF ", "")),
            nullable: true,
        }];

        let param_types_json: serde_json::Value = row.try_get("param_types")
            .map_err(|e| format!("Could not get param_types: {}", e))?;

        let arguments: Vec<NativeQueryColumnInfo> = if let Some(arr) = param_types_json.as_array() {
            arr.iter()
                .enumerate()
                .filter_map(|(idx, v)| {
                    v.as_str().and_then(|type_name| {
                        param_names.get(idx).map(|name| NativeQueryColumnInfo {
                            name: name.clone(),
                            scalar_type: map_pg_type(type_name),
                            nullable: false,
                        })
                    })
                })
                .collect()
        } else {
            vec![]
        };

        return Ok((columns, arguments));
    }

    // Fallback to regular describe for non-function queries
    let described = conn
        .describe(prepared_sql)
        .await
        .map_err(|e| format!("SQL validation failed: {}", e))?;

    let columns: Vec<NativeQueryColumnInfo> = described
        .columns()
        .iter()
        .enumerate()
        .map(|(idx, col)| NativeQueryColumnInfo {
            name: col.name().to_string(),
            scalar_type: map_pg_type(col.type_info().name()),
            nullable: described.nullable(idx).unwrap_or(true),
        })
        .collect();

    let mut arguments = Vec::new();
    if let Some(sqlx::Either::Left(params)) = described.parameters() {
        for (idx, param_type) in params.iter().enumerate() {
            if let Some(name) = param_names.get(idx) {
                arguments.push(NativeQueryColumnInfo {
                    name: name.clone(),
                    scalar_type: map_pg_type(param_type.name()),
                    nullable: false,
                });
            }
        }
    }

    Ok((columns, arguments))
}

// ─── Inject native queries into config.json and hot-reload ───────────────────

async fn inject_and_reload(
    state: &EngineState,
    connection_uri: &str,
    native_queries: &[NativeQueryEntry],
) -> anyhow::Result<()> {
    let config_dir = std::env::var("POSTGRES_METADATA_PATH")
        .unwrap_or_else(|_| "./static/postgres".to_string());
    let config_path = PathBuf::from(&config_dir).join("configuration.json");

    // Read existing configuration.json
    let config_str = tokio::fs::read_to_string(&config_path)
        .await
        .map_err(|e| anyhow::anyhow!("Failed to read configuration.json: {}", e))?;

    let mut config_json: serde_json::Value = serde_json::from_str(&config_str)
        .map_err(|e| anyhow::anyhow!("Failed to parse configuration.json: {}", e))?;

    // Build nativeQueries section in v4 format
    let mut native_queries_json = serde_json::Map::new();
    for nq in native_queries {
        // KEY: Use camelCase keys (matching GraphQL field names) so translation layer can find them
        // VALUE: Keep snake_case in "name" field for actual SQL column reference
        let columns_map: serde_json::Map<String, serde_json::Value> = nq
            .columns
            .iter()
            .map(|c| {
                let graphql_field_name = to_camel_case(&c.name);  // Key = camelCase for GraphQL
                (
                    graphql_field_name,
                    serde_json::json!({
                        "name": c.name,  // Actual database column name (snake_case)
                        "type": { "scalarType": c.scalar_type },
                        "nullable": if c.nullable { "nullable" } else { "nonNullable" }
                    }),
                )
            })
            .collect();

        let arguments_map: serde_json::Map<String, serde_json::Value> = nq
            .arguments
            .iter()
            .map(|a| {
                let graphql_arg_name = to_camel_case(&a.name);  // Key = camelCase for GraphQL
                (
                    graphql_arg_name,
                    serde_json::json!({
                        "name": a.name,  // Actual database argument name (snake_case)
                        "type": { "scalarType": a.scalar_type },
                        "nullable": if a.nullable { "nullable" } else { "nonNullable" }
                    }),
                )
            })
            .collect();

        native_queries_json.insert(
            nq.qualified_name.clone(),
            serde_json::json!({
                "sql": nq.sql,
                "columns": columns_map,
                "arguments": arguments_map,
                "description": nq.description
            }),
        );
    }

    // Inject into config JSON
    if let Some(metadata) = config_json.get_mut("metadata") {
        metadata["nativeQueries"] = serde_json::Value::Object(native_queries_json);
    } else {
        config_json["metadata"] = serde_json::json!({
            "nativeQueries": native_queries_json
        });
    }

    // Write back
    let updated_str = serde_json::to_string_pretty(&config_json)?;
    tokio::fs::write(&config_path, updated_str).await?;
    tracing::info!(
        "💾 Saved {} native queries to configuration.json",
        native_queries.len()
    );

    // Trigger hot-reload via generate_complete_metadata + swap schema
    let introspected_config =
        ndc_postgres_configuration::parse_configuration(PathBuf::from(&config_dir).as_path())
            .await
            .map_err(|e| anyhow::anyhow!("Failed to parse config after save: {}", e))?;

    tracing::info!("✅ Re-parsed configuration from disk");

    let output_dir = config_dir.clone();
    let include_tables: Vec<String> = vec![];

    let metadata_json =
        generate_complete_metadata(&introspected_config, &output_dir, &include_tables, connection_uri)
            .await
            .map_err(|e| anyhow::anyhow!("generate_complete_metadata failed: {}", e))?;

    tracing::info!("✅ Generated base metadata JSON ({} bytes)", metadata_json.len());

    // Patch metadata JSON to add native query collections + OpenDD models
    let metadata_json = patch_metadata_with_native_queries(metadata_json, native_queries)?;

    tracing::info!("✅ Patched metadata with {} native queries", native_queries.len());

    // Resolve and hot-swap
    let metadata = open_dds::Metadata::from_json_str(&metadata_json)?;

    // Save patched metadata for debugging
    if let Err(e) = tokio::fs::write("/tmp/metadata-patched.json", &metadata_json).await {
        tracing::warn!("Could not save debug metadata: {}", e);
    } else {
        tracing::info!("📝 Patched metadata saved to /tmp/metadata-patched.json");
    }
    
    // Count objects for verification
    if let Ok(meta_val) = serde_json::from_str::<serde_json::Value>(&metadata_json) {
        let obj_count = meta_val
            .pointer("/subgraphs/0/objects")
            .and_then(|v| v.as_array())
            .map(|a| a.len())
            .unwrap_or(0);
        tracing::info!("📊 Patched metadata has {} objects in subgraph 0", obj_count);
    }
    let (resolved_metadata, warnings) = metadata_resolve::resolve(
        metadata,
        &metadata_resolve::configuration::Configuration {
            unstable_features: metadata_resolve::configuration::UnstableFeatures::default(),
        },
    )
    .map_err(|e| anyhow::anyhow!("Metadata resolve failed: {:?}", e))?;

    crate::state::print_warnings(warnings);

    let new_schema = graphql_schema::GDS {
        metadata: std::sync::Arc::new(resolved_metadata.clone()),
    }
    .build_schema()
    .map_err(|e| anyhow::anyhow!("Schema build failed: {:?}", e))?;

    // Atomic swap
    {
        let mut g = state.graphql_state.write().await;
        *g = std::sync::Arc::new(new_schema);
    }
    {
        let mut r = state.resolved_metadata.write().await;
        *r = std::sync::Arc::new(resolved_metadata);
    }

    tracing::info!("🔄 GraphQL schema hot-reloaded with native queries");

    // CRITICAL: Reload the connector with updated configuration
    if let Some(connector_pool) = &state.connector_pool {
        tracing::info!("🔄 Reloading PostgreSQL connector with updated configuration...");
        
        // Re-parse configuration with native queries
        let parsed_config = ndc_postgres_configuration::parse_configuration(PathBuf::from(&config_dir).as_path())
            .await
            .map_err(|e| anyhow::anyhow!("Failed to parse config for connector reload: {}", e))?;

        let environment = ndc_postgres_configuration::environment::ProcessEnvironment {};
        let mut configuration = ndc_postgres_configuration::make_runtime_configuration(parsed_config, environment)
            .map_err(|e| anyhow::anyhow!("Failed to build runtime configuration: {}", e))?;

        // Set mutations_version to V2 (same as initial setup)
        configuration.mutations_version = Some(query_engine_metadata::metadata::mutations::MutationsVersion::V2);
        configuration.mutations_prefix = Some(String::new());

        let config = data_connector_layer::ConnectorConfig {
            name: "postgres".to_string(),
            connector_type: data_connector_layer::ConnectorType::Postgres,
            database_url: connection_uri.to_string(),
            configuration,
        };

        connector_pool.reload_connector(config).await
            .map_err(|e| anyhow::anyhow!("Failed to reload connector: {}", e))?;
        
        tracing::info!("✅ PostgreSQL connector reloaded with native queries");
    } else {
        tracing::warn!("⚠️  Connector pool not available - running in HTTP mode, native queries won't execute via direct mode");
    }

    Ok(())
}

/// Patch the OpenDD metadata JSON to add:
/// 1. NDC functions (native queries) into DataConnectorLink schema
/// 2. OpenDD Models + Commands for each native query
pub fn patch_metadata_with_native_queries(
    metadata_json: String,
    native_queries: &[NativeQueryEntry],
) -> anyhow::Result<String> {
    tracing::info!("🔧 patch_metadata_with_native_queries called with {} native queries", native_queries.len());
    let mut meta: serde_json::Value = serde_json::from_str(&metadata_json)?;

    // Build NDC function definitions for DataConnectorLink schema
    let ndc_functions: Vec<serde_json::Value> = native_queries
        .iter()
        .map(|nq| {
            let arguments: serde_json::Map<String, serde_json::Value> = nq
                .arguments
                .iter()
                .map(|a| {
                    let ndc_type = if a.nullable {
                        serde_json::json!({ "type": "nullable", "underlying_type": { "type": "named", "name": a.scalar_type } })
                    } else {
                        serde_json::json!({ "type": "named", "name": a.scalar_type })
                    };
                    (a.name.clone(), serde_json::json!({ "type": ndc_type }))
                })
                .collect();

            serde_json::json!({
                "name": nq.qualified_name,
                "description": nq.description,
                "arguments": arguments,
                "result_type": {
                    "type": "array",
                    "element_type": {
                        "type": "named",
                        "name": nq.qualified_name  // object type name
                    }
                }
            })
        })
        .collect();

    // Build NDC object types for each native query's result set
    let ndc_object_types: Vec<(String, serde_json::Value)> = native_queries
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

    // Patch DataConnectorLink in the subgraphs + add OpenDD objects
    if let Some(subgraphs) = meta.get_mut("subgraphs") {
        if let Some(subgraph_arr) = subgraphs.as_array_mut() {
            for subgraph in subgraph_arr.iter_mut() {
                if let Some(objects) = subgraph.get_mut("objects") {
                    if let Some(objects_arr) = objects.as_array_mut() {

        // Patch DataConnectorLink
                        for obj in objects_arr.iter_mut() {
                            if obj.get("kind").and_then(|v| v.as_str()) == Some("DataConnectorLink") {
                                // 1. Add NDC functions to schema
                                if let Some(funcs) = obj.pointer_mut("/definition/schema/schema/functions") {
                                    if let Some(arr) = funcs.as_array_mut() {
                                        arr.extend(ndc_functions.clone());
                                    }
                                }
                                // 2. Also add as NDC collections so Model.source.collection resolves
                                if let Some(colls) = obj.pointer_mut("/definition/schema/schema/collections") {
                                    if let Some(arr) = colls.as_array_mut() {
                                        for nq in native_queries {
                                            // Native query as collection with arguments
                                            let args: serde_json::Map<String, serde_json::Value> = nq
                                                .arguments
                                                .iter()
                                                .map(|a| {
                                                    let ndc_type = if a.nullable {
                                                        serde_json::json!({ "type": "nullable", "underlying_type": { "type": "named", "name": a.scalar_type } })
                                                    } else {
                                                        serde_json::json!({ "type": "named", "name": a.scalar_type })
                                                    };
                                                    (a.name.clone(), serde_json::json!({ "type": ndc_type }))
                                                })
                                                .collect();

                                            arr.push(serde_json::json!({
                                                "name": nq.qualified_name,
                                                "description": nq.description,
                                                "arguments": args,
                                                "type": nq.qualified_name,
                                                "uniqueness_constraints": {},
                                                "foreign_keys": {}
                                            }));
                                        }
                                    }
                                }
                                // 3. Add NDC object types for result sets
                                if let Some(otypes) = obj.pointer_mut("/definition/schema/schema/object_types") {
                                    if let Some(map) = otypes.as_object_mut() {
                                        for (type_name, type_def) in &ndc_object_types {
                                            map.insert(type_name.clone(), type_def.clone());
                                        }
                                    }
                                }
                            }
                        }
                        
                        // Add OpenDD ObjectType + Model for each native query
                        tracing::info!("🔄 Processing {} native queries to create Models", native_queries.len());
                        for nq in native_queries {
                            let type_name = to_pascal_case(&nq.qualified_name);
                            let graphql_type_name = format!("NativeQuery{}", type_name);
                            let graphql_select_name = to_camel_case(&nq.qualified_name);

                            // ObjectType: fields are an ARRAY (not map)
                            let fields_array: Vec<serde_json::Value> = nq
                                .columns
                                .iter()
                                .map(|c| {
                                    let gql_type_name = super::introspect::db_scalar_to_graphql_type(&c.scalar_type);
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

                            // DataConnector field mapping (object/map format)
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
                            tracing::info!("📦 Created ObjectType: {}", type_name);

                            // Add TypePermissions for ObjectType to expose fields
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
                            tracing::info!("📦 Added TypePermissions for: {}", type_name);

                            // Model v2 — match opendd-generator format with all required fields
                            let argument_presets: Vec<serde_json::Value> = nq
                                .arguments
                                .iter()
                                .map(|a| {
                                    let gql_type = super::introspect::db_scalar_to_graphql_type(&a.scalar_type);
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
                                    (to_camel_case(&a.name), serde_json::json!(a.name))
                                })
                                .collect();

                            let filter_type = format!("{}BoolExp", type_name);
                            let order_by_type = format!("{}OrderByExp", type_name);
                            let aggregate_type = format!("{}AggExp", type_name);
                            let arguments_input_type = format!("{}Arguments", type_name);
                            let filter_input_type = format!("{}FilterInput", type_name);
                            let aggregate_root_field = format!("{}Aggregate", graphql_select_name);

                            // If the native query has arguments, create an ObjectType for the arguments input
                            if !nq.arguments.is_empty() {
                                let arguments_fields_array: Vec<serde_json::Value> = nq
                                    .arguments
                                    .iter()
                                    .map(|a| {
                                        let gql_type_name = super::introspect::db_scalar_to_graphql_type(&a.scalar_type);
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
                            }

                            let mut model_graphql = serde_json::json!({
                                "selectUniques": [],
                                "selectMany": {
                                    "queryRootField": graphql_select_name
                                }
                            });

                            // Only set argumentsInputType if there are arguments
                            if !nq.arguments.is_empty() {
                                if let Some(obj) = model_graphql.as_object_mut() {
                                    obj.insert("argumentsInputType".to_string(), serde_json::json!(arguments_input_type));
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
                            tracing::info!("📌 Adding Model to metadata: {}", type_name);
                            objects_arr.push(model_obj);

                            // Add ModelPermissions to expose GraphQL field
                            let model_permissions = serde_json::json!({
                                "kind": "ModelPermissions",
                                "version": "v1",
                                "definition": {
                                    "modelName": type_name,
                                    "permissions": [{
                                        "role": "admin",
                                        "select": {
                                            "filter": null
                                        }
                                    }]
                                }
                            });
                            objects_arr.push(model_permissions);
                            tracing::info!("📌 Added ModelPermissions for: {}", type_name);
                        }
                    }
                }
            }
        }
    }

    Ok(serde_json::to_string(&meta)?)
}

fn to_pascal_case(s: &str) -> String {
    s.split('_')
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                None => String::new(),
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
            }
        })
        .collect()
}

fn to_camel_case(s: &str) -> String {
    let pascal = to_pascal_case(s);
    let mut c = pascal.chars();
    match c.next() {
        None => String::new(),
        Some(f) => f.to_lowercase().collect::<String>() + c.as_str(),
    }
}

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

fn map_pg_type(type_name: &str) -> String {
    let mapped = match type_name {
        "INT2" | "SMALLINT" => "int2",
        "INT4" | "INTEGER" | "INT" => "int4",
        "INT8" | "BIGINT" => "int8",
        "TEXT" => "text",
        "VARCHAR" => "varchar",
        "BOOL" | "BOOLEAN" => "bool",
        "TIMESTAMPTZ" => "timestamptz",
        "TIMESTAMP" => "timestamp",
        "DATE" => "date",
        "UUID" => "uuid",
        "JSONB" => "jsonb",
        _ => {
            let lower = type_name.to_lowercase();
            return lower;
        }
    };
    mapped.to_string()
}
