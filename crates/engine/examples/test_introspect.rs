use engine::routes::IntrospectRequest;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Setup tracing
    tracing_subscriber::fmt()
        .with_env_filter("info")
        .init();

    println!("=== Testing /introspect API with flexos database ===\n");

    let request = IntrospectRequest {
        connection_uri: std::env::var("POSTGRES_DATABASE_URL")
            .unwrap_or_else(|_| "postgresql://flexos_admin:J9a322G340yLbPQ0iA@localhost:5432/flexos".to_string()),
        output_dir: Some("./test_output".to_string()),
        excluded_schemas: vec![],
        unqualified_schemas: vec![],
        generate_metadata: true,
        include_tables: vec![],
        max_tables: 10,
    };

    println!("📍 Connection: postgresql://flexos_admin:***@10.3.16.37:5432/flexos");
    println!("📁 Output directory: ./test_output");
    println!("📊 Max tables: 10");
    println!("🔧 Generate metadata: true\n");

    // Call the introspect function directly
    println!("🚀 Starting database introspection...\n");

    match engine::routes::introspect_database(request).await {
        Ok((config_path, metadata_path, tables_count)) => {
            println!("\n✅ SUCCESS!\n");
            println!("📄 Configuration: {}", config_path);
            if let Some(meta_path) = metadata_path {
                println!("📄 Metadata: {}", meta_path);
            }
            println!("📊 Tables processed: {}", tables_count);

            // Read and show sample from generated files
            println!("\n=== Configuration Sample ===");
            if let Ok(config_content) = std::fs::read_to_string(&config_path) {
                let lines: Vec<&str> = config_content.lines().take(20).collect();
                println!("{}", lines.join("\n"));
                println!("... (truncated)");
            }
        }
        Err(e) => {
            println!("\n❌ FAILED!\n");
            println!("Error: {:?}", e);
            return Err(e);
        }
    }

    Ok(())
}
