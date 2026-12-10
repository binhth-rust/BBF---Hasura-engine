use hasura_graphql_adapter::{AdapterConfig, GraphQLAdapter};
use std::collections::HashMap;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Initialize tracing
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .init();

    println!("🧪 Testing GraphQL Adapter");
    println!("═══════════════════════════\n");

    // Configure adapter
    let database_url = std::env::var("POSTGRES_DATABASE_URL")
        .unwrap_or_else(|_| "postgresql://flexos_admin:J9a322G340yLbPQ0iA@localhost:5432/flexos".to_string());
    let metadata_path = std::env::temp_dir().join("test_metadata");

    println!("📍 Database: {}", database_url.split('@').next().unwrap_or(""));
    println!("📁 Metadata path: {}\n", metadata_path.display());

    let config = AdapterConfig::new(database_url, metadata_path)
        .with_expose_errors(true);

    // Initialize adapter (will introspect DB)
    println!("🚀 Initializing adapter (this will introspect the database)...\n");
    let adapter = GraphQLAdapter::new(config).await?;

    println!("\n✅ Adapter initialized successfully!\n");

    // Test simple query
    println!("📝 Test 1: Simple table list query");
    let query = r#"
        query {
            flexcoreFlexUsers(limit: 3) {
                id
                name
                email
            }
        }
    "#;

    println!("Query: {}", query);
    let result = adapter.execute_graphql(query, HashMap::new()).await?;
    println!("Result: {}\n", serde_json::to_string_pretty(&result)?);

    // Test query with variables
    println!("📝 Test 2: Query with variables");
    let query_with_vars = r#"
        query GetUser($userId: Int!) {
            flexcoreFlexUsers(where: { id: { _eq: $userId } }) {
                id
                name
                email
            }
        }
    "#;

    let mut variables = HashMap::new();
    variables.insert("userId".to_string(), serde_json::json!(1));

    println!("Query: {}", query_with_vars);
    println!("Variables: {:?}", variables);
    let result = adapter.execute_graphql(query_with_vars, variables).await?;
    println!("Result: {}\n", serde_json::to_string_pretty(&result)?);

    println!("═══════════════════════════");
    println!("✅ All tests passed!");

    Ok(())
}
