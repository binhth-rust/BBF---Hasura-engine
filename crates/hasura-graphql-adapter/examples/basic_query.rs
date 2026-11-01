/// Basic example showing how to use the GraphQL adapter
use hasura_graphql_adapter::{AdapterConfig, GraphQLAdapter};
use std::collections::HashMap;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Configure adapter
    let database_url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgresql://postgres:password@localhost:5432/mydb".to_string());

    let metadata_path = std::env::var("METADATA_PATH")
        .unwrap_or_else(|_| "./metadata".to_string());

    let config = AdapterConfig::new(database_url, metadata_path).with_expose_errors(true);

    println!("Initializing GraphQL adapter...");
    let adapter = GraphQLAdapter::new(config).await?;
    println!("✓ Adapter initialized");

    // Example 1: Simple query without variables
    println!("\n--- Example 1: List all users ---");
    let query = r#"
        query GetUsers {
            users {
                id
                name
                email
            }
        }
    "#;

    let result = adapter.execute_graphql(query, HashMap::new()).await?;
    println!("Result: {}", serde_json::to_string_pretty(&result)?);

    // Example 2: Query with variables
    println!("\n--- Example 2: Get specific user ---");
    let query_with_vars = r#"
        query GetUser($id: Int!) {
            users(where: { id: { _eq: $id } }) {
                id
                name
                email
                created_at
            }
        }
    "#;

    let mut variables = HashMap::new();
    variables.insert("id".to_string(), serde_json::json!(1));

    let result = adapter.execute_graphql(query_with_vars, variables).await?;
    println!("Result: {}", serde_json::to_string_pretty(&result)?);

    // Example 3: Aggregation query
    println!("\n--- Example 3: Count users ---");
    let count_query = r#"
        query CountUsers {
            users_aggregate {
                aggregate {
                    count
                }
            }
        }
    "#;

    let result = adapter.execute_graphql(count_query, HashMap::new()).await?;
    println!("Result: {}", serde_json::to_string_pretty(&result)?);

    Ok(())
}
