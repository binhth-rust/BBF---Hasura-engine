#[cfg(test)]
mod integration_tests {
    use ndc_postgres_configuration::{
        environment::ProcessEnvironment, introspect, write_parsed_configuration, ParsedConfiguration,
    };
    use std::path::PathBuf;

    #[tokio::test]
    #[ignore] // Run with: cargo test --test introspect_flexos -- --ignored
    async fn test_introspect_flexos() -> anyhow::Result<()> {
        // Setup
        let connection_uri = std::env::var("POSTGRES_DATABASE_URL")
            .unwrap_or_else(|_| "postgresql://flexos_admin:J9a322G340yLbPQ0iA@localhost:5432/flexos".to_string());
        let output_dir = "./static/flexos_test";

        unsafe {
            std::env::set_var("CONNECTION_URI", &connection_uri);
        }

        println!("\n=== Testing Introspection: flexos database ===\n");
        println!("Connection: {}", connection_uri);
        println!("Output: {}\n", output_dir);

        // Create output directory
        tokio::fs::create_dir_all(output_dir).await?;

        // Create initial config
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
        println!("🔍 Running introspection...");
        let environment = ProcessEnvironment {};
        let parsed_config = ParsedConfiguration::Version4(initial_config);
        let introspected_config = introspect(parsed_config, environment).await?;

        // Get table count
        let tables_count = match &introspected_config {
            ParsedConfiguration::Version4(config) => {
                let count = config.metadata.tables.0.len();
                println!("✅ Found {} tables", count);

                // Check if flex_users exists
                let has_flex_users = config.metadata.tables.0.keys()
                    .any(|name| name.as_str().contains("flex_users"));

                if has_flex_users {
                    println!("✅ Table 'flex_users' found!");
                } else {
                    println!("⚠️  Table 'flex_users' not found. Available tables:");
                    for (i, table_name) in config.metadata.tables.0.keys().take(10).enumerate() {
                        println!("   {}. {}", i + 1, table_name.as_str());
                    }
                }

                count
            }
            _ => 0,
        };

        // Write configuration
        println!("\n📝 Writing configuration.json...");
        let output_path = PathBuf::from(output_dir);
        write_parsed_configuration(introspected_config, &output_path).await?;

        let config_file = output_path.join("configuration.json");
        println!("✅ Configuration written to: {}", config_file.display());

        println!("\n=== Test Complete ===");
        println!("✅ {} tables introspected", tables_count);
        println!("📁 Output: {}", output_dir);

        Ok(())
    }
}
