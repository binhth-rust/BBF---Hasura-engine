# Hasura GraphQL Adapter

Simple adapter crate providing a compatibility layer for applications that need to execute GraphQL queries against a PostgreSQL database via NDC (Native Data Connector).

## Purpose

This crate wraps the HASURA_DIRECT engine with a simplified API compatible with `graphql_sql_engine`, making it easy to integrate into existing applications like `leptos-ui-main`.

## Features

- Simple API: just pass GraphQL query string + variables, get JSON result
- Direct NDC mode: bypasses HTTP connectors for better performance
- Compatible with `graphql_sql_engine` interface
- Built on production-grade Hasura v3 engine

## Usage

### Setup

Add to your `Cargo.toml`:

```toml
[dependencies]
hasura-graphql-adapter = { path = "../HASURA_DIRECT/crates/hasura-graphql-adapter" }
```

### Configuration

You need:
1. PostgreSQL database URL
2. OpenDDS metadata directory containing `metadata.json`

### Example

```rust
use hasura_graphql_adapter::{GraphQLAdapter, AdapterConfig};
use std::collections::HashMap;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Configure adapter
    let config = AdapterConfig::new(
        "postgresql://user:pass@localhost:5432/db",
        "./metadata"
    )
    .with_expose_errors(true);

    // Initialize adapter
    let adapter = GraphQLAdapter::new(config).await?;

    // Execute GraphQL query
    let query = r#"
        query GetUsers {
            users {
                id
                name
                email
            }
        }
    "#;

    let variables = HashMap::new();
    let result = adapter.execute_graphql(query, variables).await?;

    println!("Result: {}", serde_json::to_string_pretty(&result)?);

    Ok(())
}
```

### With Variables

```rust
let query = r#"
    query GetUser($id: Int!) {
        users(where: { id: { _eq: $id } }) {
            id
            name
            email
        }
    }
"#;

let mut variables = HashMap::new();
variables.insert("id".to_string(), serde_json::json!(123));

let result = adapter.execute_graphql(query, variables).await?;
```

### With Custom Role

```rust
let result = adapter.execute_graphql_with_session(
    query,
    variables,
    Some("user") // role
).await?;
```

## Migration from graphql_sql_engine

Replace:

```rust
// Old
use graphql_sql_engine::{Engine, DatabaseConfig, DatabaseDialect};

let config = DatabaseConfig {
    dialect: DatabaseDialect::PostgreSQL,
    connection_string: db_url,
    pool_config: PoolConfig::default(),
    permission_schema: Some("flexcore".to_string()),
};

let engine = Engine::new(config).await?;
let result = engine.execute_graphql_with_vars(query, variables, &session).await?;
```

With:

```rust
// New
use hasura_graphql_adapter::{GraphQLAdapter, AdapterConfig};

let config = AdapterConfig::new(db_url, metadata_path);
let adapter = GraphQLAdapter::new(config).await?;
let result = adapter.execute_graphql(query, variables).await?;
```

## Metadata Setup

Create OpenDDS metadata directory structure:

```
metadata/
├── metadata.json          # Main metadata file
└── postgres/             # PostgreSQL NDC config
    └── configuration.json
```

Example `metadata.json`:

```json
{
  "version": "v2",
  "subgraphs": [
    {
      "name": "default",
      "objects": [
        {
          "kind": "DataConnectorLink",
          "definition": {
            "name": "postgres",
            "url": { "singleUrl": "http://localhost:8080" },
            "schema": { ... }
          }
        }
      ]
    }
  ]
}
```

## Environment Variables

Set these before calling `GraphQLAdapter::new()` (or they'll use defaults):

- `POSTGRES_DATABASE_URL`: PostgreSQL connection string
- `POSTGRES_METADATA_PATH`: Path to metadata directory

## Error Handling

```rust
use hasura_graphql_adapter::GraphQLError;

match adapter.execute_graphql(query, variables).await {
    Ok(result) => println!("Success: {:?}", result),
    Err(GraphQLError::Initialization(e)) => eprintln!("Init failed: {}", e),
    Err(GraphQLError::Execution(e)) => eprintln!("Query failed: {}", e),
    Err(GraphQLError::InvalidQuery(e)) => eprintln!("Invalid GraphQL: {}", e),
    Err(e) => eprintln!("Error: {}", e),
}
```

## Performance

Direct NDC mode bypasses HTTP overhead:
- No HTTP serialization/deserialization
- Direct database connection pool
- Shared metadata cache

Typical overhead: ~1-2ms vs HTTP NDC connector latency of 5-10ms.

## Limitations

- Requires OpenDDS metadata (not auto-generated from DB schema)
- Admin session by default (use `execute_graphql_with_session` for custom roles)
- PostgreSQL only (via NDC postgres connector)

## License

Apache-2.0
