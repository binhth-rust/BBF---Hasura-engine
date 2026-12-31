use crate::EngineState;
use engine_types::{ExposeInternalErrors, HttpContext};
use std::fmt::Display;
use std::sync::Arc;

#[allow(clippy::print_stdout)]
/// Print any build warnings to stdout
pub fn print_warnings<T: Display>(warnings: Vec<T>) {
    for warning in warnings {
        println!("Warning: {warning}");
    }
}

pub fn resolve_metadata(
    opendd_metadata_json: &str,
    metadata_resolve_configuration: &metadata_resolve::configuration::Configuration,
) -> Result<(open_dds::Metadata, metadata_resolve::Metadata), anyhow::Error> {
    // Metadata
    let metadata = open_dds::Metadata::from_json_str(opendd_metadata_json)?;

    let (resolved_metadata, warnings) =
        metadata_resolve::resolve(metadata.clone(), metadata_resolve_configuration).map_err(|error| {
            let reports = metadata_resolve::to_fancy_errors(
                opendd_metadata_json,
                &error,
                ariadne::Config::new(),
            );
            for report in reports {
                report
                    .eprint(ariadne::Source::from(opendd_metadata_json))
                    .unwrap();
            }
            // return empty error to stop printing twice
            anyhow::anyhow!("error building metadata")
        })?;

    print_warnings(warnings);

    Ok((metadata, resolved_metadata))
}

/// Build the engine state - include metadata context.
pub fn build_state(
    expose_internal_errors: ExposeInternalErrors,
    raw_metadata: open_dds::Metadata,
    resolved_metadata: metadata_resolve::Metadata,
    ndc_response_size_limit: usize,
) -> Result<EngineState, anyhow::Error> {
    // Metadata
    let resolved_metadata = Arc::new(resolved_metadata);

    let http_context = HttpContext {
        client: reqwest::Client::new(),
        ndc_response_size_limit: Some(ndc_response_size_limit),
        connector_pool: None,
    };

    let schema = graphql_schema::GDS {
        metadata: resolved_metadata.clone(),
    }
    .build_schema()?;

    let state = EngineState {
        expose_internal_errors,
        http_context,
        graphql_state: Arc::new(tokio::sync::RwLock::new(Arc::new(schema))),
        resolved_metadata: Arc::new(tokio::sync::RwLock::new(resolved_metadata)),
        raw_metadata: Arc::new(tokio::sync::RwLock::new(raw_metadata)),
        connector_pool: None, // Will be set later via set_connector_pool()
        metadata_cache: Arc::new(crate::metadata_cache::MetadataCache::new()),
        // Initialize parse cache with 50,000 entries (production default)
        // Each entry ~200-500 bytes, total ~10-25MB memory
        parse_cache: graphql_frontend::ParseCache::new(50_000),
        // Initialize empty native queries cache
        native_queries_cache: Arc::new(tokio::sync::RwLock::new(Vec::new())),
        feature_flags: Arc::new(crate::feature_flags::FeatureFlags::from_env()),
    };
    Ok(state)
}

/// Build the engine state with direct NDC integration
pub async fn build_state_with_direct_ndc(
    expose_internal_errors: ExposeInternalErrors,
    raw_metadata: open_dds::Metadata,
    resolved_metadata: metadata_resolve::Metadata,
    ndc_response_size_limit: usize,
    enable_direct_mode: bool,
    shared_pool: Option<sqlx::PgPool>,
) -> Result<EngineState, anyhow::Error> {
    // Metadata
    let resolved_metadata = Arc::new(resolved_metadata);

    // Initialize connector pool if direct mode is enabled
    let connector_pool = if enable_direct_mode {
        // Read env vars for database configuration
        let database_url = std::env::var("POSTGRES_DATABASE_URL")
            .unwrap_or_else(|_| "postgresql://flexos_admin:J9a322G340yLbPQ0iA@localhost:5432/flexos".to_string());

        let config_dir = std::env::var("POSTGRES_METADATA_PATH")
            .unwrap_or_else(|_| "./static/postgres".to_string());

        tracing::info!("Initializing direct NDC mode with database: {}", mask_password(&database_url));

        // Parse configuration from existing file
        let config_path = std::path::Path::new(&config_dir);

        tracing::debug!("Parsing configuration from: {:?}", config_path);

        let parsed_config = ndc_postgres_configuration::parse_configuration(config_path).await?;

        let environment = ndc_postgres_configuration::environment::ProcessEnvironment {};
        let mut configuration = ndc_postgres_configuration::make_runtime_configuration(parsed_config, environment)?;

        // FIX: Set mutations_version to V2 for Direct NDC mode
        // This is required for mutation translation to work properly
        configuration.mutations_version = Some(query_engine_metadata::metadata::mutations::MutationsVersion::V2);
        configuration.mutations_prefix = Some(String::new());

        tracing::info!("✓ Mutations enabled with version V2");

        // Create connector config
        let config = data_connector_layer::ConnectorConfig {
            name: "postgres".to_string(),
            connector_type: data_connector_layer::ConnectorType::Postgres,
            database_url: database_url.clone(),
            configuration,
        };

        // Initialize pool manager
        let pool_manager = data_connector_layer::ConnectorPoolManager::new();

        if let Some(bbf_pool) = shared_pool {
            tracing::info!("🔗 Using SHARED connection pool from BBF engine");
            pool_manager.init_from_config_with_pool(config, bbf_pool).await?;
        } else {
            tracing::warn!("⚠️  No shared pool provided - NDC creating SEPARATE pool");
            pool_manager.init_from_config(config).await?;
        }

        tracing::info!("✓ Direct NDC mode initialized successfully");
        Some(Arc::new(pool_manager))
    } else {
        tracing::info!("Direct NDC mode disabled, using HTTP connectors");
        None
    };

    // Create HttpContext with connector pool
    let http_context = HttpContext {
        client: reqwest::Client::new(),
        ndc_response_size_limit: Some(ndc_response_size_limit),
        connector_pool: connector_pool.clone(),
    };

    let schema = graphql_schema::GDS {
        metadata: resolved_metadata.clone(),
    }
    .build_schema()?;

    let state = EngineState {
        expose_internal_errors,
        http_context,
        graphql_state: Arc::new(tokio::sync::RwLock::new(Arc::new(schema))),
        resolved_metadata: Arc::new(tokio::sync::RwLock::new(resolved_metadata)),
        raw_metadata: Arc::new(tokio::sync::RwLock::new(raw_metadata)),
        connector_pool,
        metadata_cache: Arc::new(crate::metadata_cache::MetadataCache::new()),
        // Initialize parse cache with 50,000 entries (production default)
        parse_cache: graphql_frontend::ParseCache::new(50_000),
        // Initialize empty native queries cache
        native_queries_cache: Arc::new(tokio::sync::RwLock::new(Vec::new())),
        feature_flags: Arc::new(crate::feature_flags::FeatureFlags::from_env()),
    };
    Ok(state)
}

fn mask_password(url: &str) -> String {
    if let Some(at_pos) = url.rfind('@') {
        if let Some(colon_pos) = url[..at_pos].rfind(':') {
            return format!("{}:****{}", &url[..colon_pos], &url[at_pos..]);
        }
    }
    url.to_string()
}
