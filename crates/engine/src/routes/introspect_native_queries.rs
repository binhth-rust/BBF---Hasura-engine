use axum::{extract::State, http::StatusCode, response::IntoResponse, Json};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::services::{
    database_detector::DatabaseType,
    native_query_parser::parse_native_query,
    sql_directory_scanner::{SqlDirectoryScanner, SqlFileInfo},
    sql_file_introspector::parse_sql_file,
};
use crate::EngineState;

#[derive(Debug, Deserialize)]
pub struct IntrospectNativeQueriesRequest {
    /// Base directory containing database-specific folders
    /// Default: "./queries"
    #[serde(default = "default_queries_dir")]
    pub base_directory: String,

    /// Override auto-detection (optional)
    #[serde(default)]
    pub database_type: Option<DatabaseType>,

    /// Connection URI (optional, uses env var if not provided)
    #[serde(default)]
    pub connection_uri: Option<String>,
}

fn default_queries_dir() -> String {
    "./queries".to_string()
}

#[derive(Debug, Serialize)]
pub struct IntrospectNativeQueriesResponse {
    pub success: bool,
    pub detected_database: String,
    pub scanned_directory: String,
    pub available_databases: Vec<String>,
    pub scanned: usize,
    pub processed: usize,
    pub failed: usize,
    pub results: Vec<FileIntrospectResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct FileIntrospectResult {
    pub file: String,
    pub name: String,
    pub namespace: Option<String>,
    pub qualified_name: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub columns_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Auto-detect database type and introspect SQL files
pub async fn handle_introspect_native_queries(
    State(_state): State<EngineState>,
    Json(request): Json<IntrospectNativeQueriesRequest>,
) -> impl IntoResponse {
    tracing::info!("🔍 Starting native query introspection...");

    // Get connection URI
    let connection_uri = request
        .connection_uri
        .or_else(|| std::env::var("POSTGRES_DATABASE_URL").ok())
        .unwrap_or_else(|| {
            "postgresql://flexos_admin:J9a322G340yLbPQ0iA@10.3.16.37:5432/flexos".to_string()
        });

    // 1. Detect database type from connection string
    let database_type = match request.database_type {
        Some(db_type) => db_type,
        None => match DatabaseType::from_connection_string(&connection_uri) {
            Ok(db) => db,
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(IntrospectNativeQueriesResponse {
                        success: false,
                        detected_database: "unknown".to_string(),
                        scanned_directory: "".to_string(),
                        available_databases: vec![],
                        scanned: 0,
                        processed: 0,
                        failed: 0,
                        results: vec![],
                        error: Some(e),
                    }),
                );
            }
        },
    };

    tracing::info!(
        "🗄️  Detected database type: {}",
        database_type.display_name()
    );

    let base_dir = PathBuf::from(&request.base_directory);

    // 2. List available database directories
    let available_databases_types =
        SqlDirectoryScanner::list_available_database_directories(&base_dir)
            .await
            .unwrap_or_default();
    let available_databases: Vec<String> = available_databases_types
        .iter()
        .map(|db| db.directory_name().to_string())
        .collect();

    // 3. Create scanner for detected database type
    let scanner = SqlDirectoryScanner::new(base_dir.clone(), database_type);

    // 4. Check if database directory exists
    if !scanner.check_database_directory_exists() {
        return (
            StatusCode::NOT_FOUND,
            Json(IntrospectNativeQueriesResponse {
                success: false,
                detected_database: database_type.directory_name().to_string(),
                scanned_directory: scanner.get_database_directory().display().to_string(),
                available_databases: available_databases.clone(),
                scanned: 0,
                processed: 0,
                failed: 0,
                results: vec![],
                error: Some(format!(
                    "Database directory not found: {}. Available: {:?}",
                    database_type.directory_name(),
                    &available_databases
                )),
            }),
        );
    }

    // 5. Scan for SQL files
    let sql_files = match scanner.scan().await {
        Ok(files) => files,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(IntrospectNativeQueriesResponse {
                    success: false,
                    detected_database: database_type.directory_name().to_string(),
                    scanned_directory: scanner.get_database_directory().display().to_string(),
                    available_databases: available_databases.clone(),
                    scanned: 0,
                    processed: 0,
                    failed: 0,
                    results: vec![],
                    error: Some(e),
                }),
            );
        }
    };

    tracing::info!("📂 Found {} SQL files to process", sql_files.len());

    // 6. Process each SQL file
    let mut results = Vec::new();
    let mut processed = 0;
    let mut failed = 0;

    for file_info in &sql_files {
        match process_sql_file(&connection_uri, file_info).await {
            Ok((cols, args)) => {
                processed += 1;
                results.push(FileIntrospectResult {
                    file: file_info.relative_path.display().to_string(),
                    name: file_info.get_query_name(),
                    namespace: file_info.get_namespace(),
                    qualified_name: file_info.get_qualified_name(),
                    status: "processed".to_string(),
                    columns_count: Some(cols),
                    arguments_count: Some(args),
                    error: None,
                });
            }
            Err(e) => {
                failed += 1;
                tracing::warn!("Failed to process {}: {}", file_info.path.display(), e);
                results.push(FileIntrospectResult {
                    file: file_info.relative_path.display().to_string(),
                    name: file_info.get_query_name(),
                    namespace: file_info.get_namespace(),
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
        "✅ Native query introspection complete: {} processed, {} failed",
        processed,
        failed
    );

    (
        StatusCode::OK,
        Json(IntrospectNativeQueriesResponse {
            success: true,
            detected_database: database_type.directory_name().to_string(),
            scanned_directory: scanner.get_database_directory().display().to_string(),
            available_databases.clone(),
            scanned: sql_files.len(),
            processed,
            failed,
            results,
            error: None,
        }),
    )
}

async fn process_sql_file(
    connection_uri: &str,
    file_info: &SqlFileInfo,
) -> Result<(usize, usize), String> {
    // Parse SQL file
    let (sql, metadata) = parse_sql_file(&file_info.path)?;

    tracing::debug!(
        "Processing native query '{}' from {}",
        metadata.name,
        file_info.path.display()
    );

    // Parse SQL template to extract parameters
    let parts = parse_native_query(&sql);
    let (prepared_sql, param_names) = parts.to_prepared_sql();

    tracing::debug!("Prepared SQL: {}", prepared_sql);
    tracing::debug!("Parameters: {:?}", param_names);

    // Extract metadata from database using sqlx
    let (columns, arguments) =
        extract_metadata_from_database(connection_uri, &prepared_sql, &param_names).await?;

    tracing::debug!(
        "Extracted {} columns and {} arguments",
        columns.len(),
        arguments.len()
    );

    // TODO: Save to configuration.json
    // For now, just return counts
    Ok((columns.len(), arguments.len()))
}

async fn extract_metadata_from_database(
    connection_uri: &str,
    prepared_sql: &str,
    param_names: &[String],
) -> Result<(Vec<ColumnInfo>, BTreeMap<String, ColumnInfo>), String> {
    use sqlx::{Column, Connection, Executor, TypeInfo};

    // Connect to database
    let mut conn = sqlx::postgres::PgConnection::connect(connection_uri)
        .await
        .map_err(|e| format!("Database connection failed: {}", e))?;

    // Use DESCRIBE to get metadata without executing
    let described = conn
        .describe(prepared_sql)
        .await
        .map_err(|e| format!("SQL validation failed: {}", e))?;

    // Extract column information
    let mut columns = Vec::new();
    for (idx, col) in described.columns().iter().enumerate() {
        let is_nullable = described.nullable(idx).unwrap_or(true);

        columns.push(ColumnInfo {
            name: col.name().to_string(),
            scalar_type: map_pg_type_to_scalar(col.type_info().name()),
            nullable: is_nullable,
        });
    }

    // Extract parameter types
    let mut arguments = BTreeMap::new();
    if let Some(sqlx::Either::Left(params)) = described.parameters() {
        for (idx, param_type) in params.iter().enumerate() {
            if let Some(param_name) = param_names.get(idx) {
                arguments.insert(
                    param_name.clone(),
                    ColumnInfo {
                        name: param_name.clone(),
                        scalar_type: map_pg_type_to_scalar(param_type.name()),
                        nullable: false, // Parameters are non-nullable by default
                    },
                );
            }
        }
    }

    Ok((columns, arguments))
}

#[derive(Debug, Clone)]
struct ColumnInfo {
    name: String,
    scalar_type: String,
    nullable: bool,
}

fn map_pg_type_to_scalar(type_name: &str) -> String {
    let scalar = match type_name {
        "INT2" | "SMALLINT" => "int2",
        "INT4" | "INTEGER" | "INT" => "int4",
        "INT8" | "BIGINT" => "int8",
        "TEXT" => "text",
        "VARCHAR" => "varchar",
        "CHAR" => "char",
        "BPCHAR" => "bpchar",
        "BOOL" | "BOOLEAN" => "bool",
        "FLOAT4" | "REAL" => "float4",
        "FLOAT8" | "DOUBLE PRECISION" => "float8",
        "NUMERIC" | "DECIMAL" => "numeric",
        "MONEY" => "money",
        "TIMESTAMPTZ" | "TIMESTAMP WITH TIME ZONE" => "timestamptz",
        "TIMESTAMP" | "TIMESTAMP WITHOUT TIME ZONE" => "timestamp",
        "DATE" => "date",
        "TIME" => "time",
        "TIMETZ" | "TIME WITH TIME ZONE" => "timetz",
        "UUID" => "uuid",
        "JSON" => "json",
        "JSONB" => "jsonb",
        "BYTEA" => "bytea",
        _ => {
            let lower = type_name.to_lowercase();
            return lower;
        }
    };
    scalar.to_string()
}

/// List available database directories
pub async fn handle_list_available_databases(
    Json(request): Json<IntrospectNativeQueriesRequest>,
) -> impl IntoResponse {
    let base_dir = PathBuf::from(&request.base_directory);

    let available = SqlDirectoryScanner::list_available_database_directories(&base_dir)
        .await
        .unwrap_or_default();

    let connection_uri = request
        .connection_uri
        .or_else(|| std::env::var("POSTGRES_DATABASE_URL").ok());

    let current_database = connection_uri
        .and_then(|uri| DatabaseType::from_connection_string(&uri).ok())
        .map(|db| db.directory_name().to_string());

    (
        StatusCode::OK,
        Json(serde_json::json!({
            "available_databases": available
                .iter()
                .map(|db| db.directory_name())
                .collect::<Vec<_>>(),
            "current_database": current_database
        })),
    )
}
