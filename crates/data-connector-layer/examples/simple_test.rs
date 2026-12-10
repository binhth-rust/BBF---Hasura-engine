use anyhow::Result;
use data_connector_layer::{postgres::PostgresConnector, DataConnector};
use query_engine_metadata::metadata::NativeOperations;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter("data_connector_layer=info,sqlx=warn")
        .init();

    println!("================================================================================");
    println!("NDC Direct Integration - PostgreSQL Health Check");
    println!("================================================================================\n");

    let database_url = std::env::var("POSTGRES_DATABASE_URL")
        .unwrap_or_else(|_| "postgresql://flexos_admin:J9a322G340yLbPQ0iA@localhost:5432/flexos".to_string());
    println!("📋 Database: {}\n", mask_password(database_url));

    println!("🔌 Creating connector with minimal configuration...");

    // Create minimal metadata
    let metadata = query_engine_metadata::metadata::Metadata {
        tables: query_engine_metadata::metadata::TablesInfo(std::collections::BTreeMap::new()),
        composite_types: query_engine_metadata::metadata::CompositeTypes(std::collections::BTreeMap::new()),
        native_operations: NativeOperations::default(),
        scalar_types: query_engine_metadata::metadata::ScalarTypes(std::collections::BTreeMap::new()),
    };

    let configuration = ndc_postgres_configuration::Configuration {
        metadata,
        configuration_version_tag: ndc_postgres_configuration::VersionTag::Version5,
        pool_settings: ndc_postgres_configuration::PoolSettings::default(),
        connection_settings: ndc_postgres_configuration::ConnectionSettings::Static {
            connection_uri: ndc_postgres_configuration::Redacted::new(database_url.to_string()),
            ssl: ndc_postgres_configuration::Redacted::new(None),
        },
        isolation_level: ndc_postgres_configuration::IsolationLevel::ReadCommitted,
        mutations_version: None,
        mutations_prefix: None,
    };

    let connector = PostgresConnector::new(database_url, configuration).await?;
    println!("  ✓ Connector created successfully\n");

    println!("💚 Running health check...");
    connector.health_check().await?;
    println!("  ✓ Health check PASSED!\n");

    println!("================================================================================");
    println!("✅ DIRECT NDC INTEGRATION TEST SUCCESSFUL!");
    println!();
    println!("   📊 Summary:");
    println!("   • Connected to: {}", mask_password(database_url));
    println!("   • Health check: PASSED");
    println!("   • Integration: ndc-postgres v3.1.0-upgraded (ndc-models v0.2.12)");
    println!("   • Mode: Direct crate usage (NO HTTP calls)");
    println!("================================================================================");

    Ok(())
}

fn mask_password(url: &str) -> String {
    if let Some(at_pos) = url.rfind('@') {
        if let Some(colon_pos) = url[..at_pos].rfind(':') {
            return format!("{}:****{}", &url[..colon_pos], &url[at_pos..]);
        }
    }
    url.to_string()
}
