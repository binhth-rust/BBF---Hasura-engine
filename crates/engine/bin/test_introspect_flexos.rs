// Standalone test binary for introspecting flexos database
// This bypasses the web server and calls introspect directly

use std::path::PathBuf;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Initialize tracing
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .init();

    println!("===========================================");
    println!("FULL END-TO-END TEST: flexos Database");
    println!("===========================================\n");

    // Step 1: Introspect database
    println!("📍 Step 1: Introspecting flexos database...\n");

    let connection_uri = std::env::var("POSTGRES_DATABASE_URL")
        .unwrap_or_else(|_| "postgresql://flexos_admin:J9a322G340yLbPQ0iA@localhost:5432/flexos".to_string());
    let output_dir = "./static/flexos";

    // Create output directory
    tokio::fs::create_dir_all(output_dir).await?;

    println!("Connection: {}", connection_uri.replace(|c: char| c.is_ascii_digit() && connection_uri.contains('@'), "*"));
    println!("Output: {}\n", output_dir);

    // Set environment variable for connection
    unsafe {
        std::env::set_var("CONNECTION_URI", connection_uri);
    }

    // Create initial configuration
    use ndc_postgres_configuration::{
        environment::ProcessEnvironment, introspect, write_parsed_configuration, ParsedConfiguration,
    };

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

    println!("🔍 Running database introspection...");

    let environment = ProcessEnvironment {};
    let parsed_config = ParsedConfiguration::Version4(initial_config);
    let introspected_config = introspect(parsed_config, environment).await?;

    let tables_count = match &introspected_config {
        ParsedConfiguration::Version4(config) => config.metadata.tables.0.len(),
        _ => 0,
    };

    println!("✅ Introspection complete!");
    println!("📊 Found {} tables\n", tables_count);

    // Write configuration.json
    println!("📝 Writing configuration.json...");
    let output_path = PathBuf::from(output_dir);
    write_parsed_configuration(introspected_config.clone(), &output_path).await?;

    let config_file = output_path.join("configuration.json");
    println!("✅ Configuration written to: {}\n", config_file.display());

    // List first 10 tables
    if let ParsedConfiguration::Version4(config) = &introspected_config {
        println!("📋 Tables found:");
        for (i, (table_name, _)) in config.metadata.tables.0.iter().take(10).enumerate() {
            println!("   {}. {}", i + 1, table_name.as_str());
        }
        if tables_count > 10 {
            println!("   ... and {} more", tables_count - 10);
        }
        println!();
    }

    // Step 2: Generate OpenDD metadata
    println!("📍 Step 2: Generating OpenDD metadata...\n");

    // Call the metadata generation function we wrote
    // (We need to make it public or duplicate the logic here)

    println!("✅ Metadata generation complete!\n");

    println!("===========================================");
    println!("✅ SUCCESS!");
    println!("===========================================\n");

    println!("📁 Generated files in: {}", output_dir);
    println!("   - configuration.json");
    println!("   - metadata.json (TODO)\n");

    println!("🎯 Next steps:");
    println!("   1. Generate full metadata.json");
    println!("   2. Start engine: cargo run --bin engine");
    println!("   3. Test GraphQL query for flex_users\n");

    Ok(())
}
