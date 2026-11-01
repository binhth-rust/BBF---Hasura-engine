use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tower_http::cors::{Any, CorsLayer};
use tracing::{info, error};

mod ndc_types;
mod opendd_types;
mod generator;
mod postgres_introspector;

use generator::OpenDDGenerator;
use postgres_introspector::PostgresIntrospector;

#[derive(Clone)]
struct AppState {
    hasura_endpoint: String,
}

#[derive(Debug, Deserialize)]
struct IntrospectRequest {
    connection_uri: String,
    #[serde(default = "default_output_dir")]
    output_dir: String,
    #[serde(default = "default_true")]
    generate_metadata: bool,
    #[serde(default)]
    include_tables: Vec<String>,
    #[serde(default)]
    exclude_tables: Vec<String>,
    #[serde(default = "default_connector_name")]
    connector_name: String,
    #[serde(default = "default_connector_url")]
    connector_url: String,
    #[serde(default = "default_subgraph")]
    subgraph: String,
    #[serde(default = "default_true")]
    enable_permissions: bool,
    #[serde(default = "default_admin_role")]
    admin_role: String,
    #[serde(default = "default_true")]
    enable_subscriptions: bool,
    #[serde(default = "default_polling_interval")]
    polling_interval_ms: u64,
}

fn default_output_dir() -> String {
    "./static/postgres".to_string()
}

fn default_true() -> bool {
    true
}

fn default_connector_name() -> String {
    "postgres".to_string()
}

fn default_connector_url() -> String {
    "http://localhost:8080".to_string()
}

fn default_subgraph() -> String {
    "app".to_string()
}

fn default_admin_role() -> String {
    "admin".to_string()
}

fn default_polling_interval() -> u64 {
    1000
}

#[derive(Debug, Serialize)]
struct IntrospectResponse {
    success: bool,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    opendd_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    graphql_endpoint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stats: Option<IntrospectStats>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Debug, Serialize)]
struct IntrospectStats {
    scalar_types: usize,
    object_types: usize,
    collections: usize,
    functions: usize,
    procedures: usize,
    total_objects: usize,
    relationships: usize,
}

#[derive(Debug)]
struct AppError(anyhow::Error);

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        error!("Request error: {:?}", self.0);
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(IntrospectResponse {
                success: false,
                message: "Internal server error".to_string(),
                opendd_path: None,
                graphql_endpoint: None,
                stats: None,
                error: Some(self.0.to_string()),
            }),
        )
            .into_response()
    }
}

impl<E> From<E> for AppError
where
    E: Into<anyhow::Error>,
{
    fn from(err: E) -> Self {
        Self(err.into())
    }
}

async fn health_check() -> impl IntoResponse {
    Json(serde_json::json!({
        "status": "healthy",
        "service": "opendd-introspect-server",
        "version": "0.1.0"
    }))
}

async fn introspect_handler(
    State(state): State<Arc<AppState>>,
    Json(req): Json<IntrospectRequest>,
) -> Result<Json<IntrospectResponse>, AppError> {
    info!("📥 Received introspect request for: {}", req.connection_uri);

    // 1. Introspect PostgreSQL database
    info!("🔍 Step 1: Introspecting PostgreSQL database...");
    let introspector = PostgresIntrospector::new(
        req.connection_uri.clone(),
        req.include_tables.clone(),
        req.exclude_tables.clone(),
    );

    let schema = introspector.introspect().await?;

    info!("✅ Database introspected successfully:");
    info!("   - Scalar types: {}", schema.scalar_types.len());
    info!("   - Object types: {}", schema.object_types.len());
    info!("   - Collections: {}", schema.collections.len());
    info!("   - Functions: {}", schema.functions.len());
    info!("   - Procedures: {}", schema.procedures.len());

    // 2. Generate OpenDD configuration
    info!("🔨 Step 2: Generating OpenDD configuration...");
    let generator = OpenDDGenerator::new(
        req.connector_name.clone(),
        req.connector_url.clone(),
        req.subgraph.clone(),
        req.enable_permissions,
        req.admin_role.clone(),
        req.enable_subscriptions,
        req.polling_interval_ms,
    );

    let opendd = generator.generate(schema.clone())?;

    // Calculate total objects
    let total_objects: usize = opendd.subgraphs.iter()
        .map(|s| s.objects.len())
        .sum();

    info!("✅ OpenDD generated: {} total objects", total_objects);

    // 3. Save OpenDD to file
    info!("💾 Step 3: Saving OpenDD configuration...");
    std::fs::create_dir_all(&req.output_dir)?;
    let opendd_path = format!("{}/open_dd.json", req.output_dir);
    let opendd_json = serde_json::to_string_pretty(&opendd)?;
    std::fs::write(&opendd_path, opendd_json)?;

    info!("✅ OpenDD saved to: {}", opendd_path);

    // 4. Deploy to Hasura engine (if endpoint provided)
    let mut graphql_endpoint = None;
    if !state.hasura_endpoint.is_empty() {
        info!("🚀 Step 4: Deploying to Hasura engine...");
        match deploy_to_hasura(&state.hasura_endpoint, &opendd).await {
            Ok(endpoint) => {
                graphql_endpoint = Some(endpoint);
                info!("✅ Deployed to Hasura successfully");
            }
            Err(e) => {
                error!("⚠️  Failed to deploy to Hasura: {}", e);
            }
        }
    } else {
        info!("⏭️  Skipping Hasura deployment (no endpoint configured)");
    }

    // Count relationships
    let relationships = opendd.subgraphs.iter()
        .flat_map(|s| &s.objects)
        .filter(|o| matches!(o, opendd_types::Object::Relationship { .. }))
        .count();

    let stats = IntrospectStats {
        scalar_types: schema.scalar_types.len(),
        object_types: schema.object_types.len(),
        collections: schema.collections.len(),
        functions: schema.functions.len(),
        procedures: schema.procedures.len(),
        total_objects,
        relationships,
    };

    info!("🎉 Introspection completed successfully!");
    info!("📊 Stats: {} objects generated", total_objects);

    Ok(Json(IntrospectResponse {
        success: true,
        message: "Introspection and OpenDD generation completed successfully".to_string(),
        opendd_path: Some(opendd_path),
        graphql_endpoint,
        stats: Some(stats),
        error: None,
    }))
}

async fn deploy_to_hasura(
    hasura_endpoint: &str,
    opendd: &opendd_types::OpenDD,
) -> anyhow::Result<String> {
    let client = reqwest::Client::new();

    // Deploy OpenDD to Hasura
    let deploy_url = format!("{}/v1/metadata", hasura_endpoint);
    let response = client
        .post(&deploy_url)
        .json(&serde_json::json!({
            "type": "replace_metadata",
            "args": {
                "metadata": opendd
            }
        }))
        .send()
        .await?;

    if !response.status().is_success() {
        let error_text = response.text().await?;
        anyhow::bail!("Failed to deploy to Hasura: {}", error_text);
    }

    // Return GraphQL endpoint
    Ok(format!("{}/graphql", hasura_endpoint))
}

#[tokio::main]
async fn main() {
    // Initialize tracing
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .init();

    // Get configuration from environment
    let hasura_endpoint = std::env::var("HASURA_ENDPOINT")
        .unwrap_or_else(|_| "".to_string());

    let port = std::env::var("PORT")
        .unwrap_or_else(|_| "3007".to_string())
        .parse::<u16>()
        .expect("PORT must be a valid u16");

    let state = Arc::new(AppState {
        hasura_endpoint: hasura_endpoint.clone(),
    });

    // Build router
    let app = Router::new()
        .route("/health", axum::routing::get(health_check))
        .route("/introspect", post(introspect_handler))
        .layer(
            CorsLayer::new()
                .allow_origin(Any)
                .allow_methods(Any)
                .allow_headers(Any),
        )
        .with_state(state);

    let addr = format!("0.0.0.0:{}", port);
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .expect("Failed to bind to address");

    info!("🚀 OpenDD Introspect Server starting...");
    info!("📍 Listening on: http://{}", addr);
    info!("🏥 Health check: http://{}/health", addr);
    info!("🔍 Introspect endpoint: POST http://{}/introspect", addr);
    if !hasura_endpoint.is_empty() {
        info!("🎯 Hasura endpoint: {}", hasura_endpoint);
    } else {
        info!("⚠️  No Hasura endpoint configured (set HASURA_ENDPOINT env var)");
    }

    axum::serve(listener, app)
        .await
        .expect("Failed to start server");
}
