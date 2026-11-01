# Migration Guide: graphql_sql_engine → hasura-graphql-adapter

## Overview

This guide walks through replacing `graphql_sql_engine` with `hasura-graphql-adapter` in `leptos-ui-main`.

## Benefits

- **Performance**: Direct NDC bypasses HTTP overhead (5-10ms → 1-2ms)
- **Production-grade**: Built on Hasura v3 engine
- **Feature-rich**: Advanced query planning, permissions, relationships
- **Maintained**: Active development vs custom implementation

## Prerequisites

1. OpenDDS metadata directory with `metadata.json`
2. PostgreSQL NDC connector configuration
3. Database URL and schema info

## Step 1: Add Dependency

Edit `leptos-ui-main/server/Cargo.toml`:

```toml
[dependencies]
# Remove old engine
# graphql_sql_engine = { path = "../crates/graphql_sql_engine", features = ["server"] }

# Add new adapter
hasura-graphql-adapter = { path = "../../HASURA_DIRECT/crates/hasura-graphql-adapter" }
```

## Step 2: Update GraphQL Handler

Edit `leptos-ui-main/server/src/api/graphql.rs`:

### Before (graphql_sql_engine):

```rust
use graphql_sql_engine::{Engine, DatabaseConfig, DatabaseDialect, PoolConfig};

static GRAPHQL_ENGINE: OnceCell<Arc<Engine>> = OnceCell::const_new();

pub async fn init_graphql_engine() -> Result<(), Box<dyn std::error::Error>> {
    GRAPHQL_ENGINE
        .get_or_try_init(|| async {
            let connection_string = build_connection_string()?;
            let config = DatabaseConfig {
                dialect: DatabaseDialect::PostgreSQL,
                connection_string,
                pool_config: PoolConfig::default(),
                permission_schema: Some("flexcore".to_string()),
            };
            let engine = Engine::new(config).await?;
            Ok(Arc::new(engine))
        })
        .await
        .map(|_| ())
}

pub async fn graphql_handler(
    axum::Json(request): axum::Json<graphql_sql_engine::api::GraphQLRequest>,
) -> Result<axum::Json<serde_json::Value>, (StatusCode, Json<Value>)> {
    let engine = get_graphql_engine().ok_or_else(|| ...)?;
    let session = Session::new("user");
    let variables: HashMap<String, Value> = request.variables.into_iter().collect();
    let result = engine.execute_graphql_with_vars(&request.query, variables, &session).await?;
    Ok(axum::Json(result))
}
```

### After (hasura-graphql-adapter):

```rust
use hasura_graphql_adapter::{GraphQLAdapter, AdapterConfig};

static GRAPHQL_ADAPTER: OnceCell<Arc<GraphQLAdapter>> = OnceCell::const_new();

pub async fn init_graphql_engine() -> Result<(), Box<dyn std::error::Error>> {
    GRAPHQL_ADAPTER
        .get_or_try_init(|| async {
            let database_url = build_connection_string()?;
            let metadata_path = std::env::var("METADATA_PATH")
                .unwrap_or_else(|_| "./metadata".to_string());
            
            let config = AdapterConfig::new(database_url, metadata_path)
                .with_expose_errors(true);
            
            let adapter = GraphQLAdapter::new(config).await?;
            Ok(Arc::new(adapter))
        })
        .await
        .map(|_| ())
}

pub fn get_graphql_adapter() -> Option<Arc<GraphQLAdapter>> {
    GRAPHQL_ADAPTER.get().cloned()
}

pub async fn graphql_handler(
    axum::Json(request): axum::Json<serde_json::Value>,
) -> Result<axum::Json<serde_json::Value>, (StatusCode, Json<Value>)> {
    let adapter = get_graphql_adapter().ok_or_else(|| ...)?;
    
    // Extract query and variables from request
    let query = request["query"].as_str().ok_or_else(|| ...)?;
    let variables: HashMap<String, Value> = request
        .get("variables")
        .and_then(|v| v.as_object())
        .map(|obj| obj.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
        .unwrap_or_default();
    
    let result = adapter.execute_graphql(query, variables).await
        .map_err(|e| ...)?;
    
    Ok(axum::Json(result))
}
```

## Step 3: Update Mutation Helpers

Edit `leptos-ui-main/server/src/api/process_mutation.rs`:

### Before:

```rust
use graphql_sql_engine::connectors::SqlDialect;
use graphql_sql_engine::{build_pk_where_clause, build_set_clause_typed, Session, SqlValue};
```

### After:

These SQL helpers are no longer needed - HASURA_DIRECT handles mutations via GraphQL directly:

```rust
// Remove manual SQL building
// Use GraphQL mutations instead:

let mutation = r#"
    mutation UpdateUser($id: Int!, $data: users_set_input!) {
        update_users(where: { id: { _eq: $id } }, _set: $data) {
            affected_rows
            returning {
                id
                name
                updated_at
            }
        }
    }
"#;

let mut variables = HashMap::new();
variables.insert("id".to_string(), json!(user_id));
variables.insert("data".to_string(), json!({
    "name": new_name,
    "email": new_email
}));

adapter.execute_graphql(mutation, variables).await?
```

## Step 4: Create Metadata Directory

Create `leptos-ui-main/metadata/` structure:

```bash
mkdir -p leptos-ui-main/metadata/postgres
```

Create `metadata/metadata.json` - see example in HASURA_DIRECT docs or use Hasura DDN CLI:

```bash
# If you have Hasura DDN CLI
ddn supergraph init
ddn connector init postgres --hub-connector hasura/postgres
```

Or manually create metadata from your existing schema.

## Step 5: Environment Variables

Update `.env` or docker-compose:

```bash
# Required
DATABASE_URL=postgresql://user:pass@host:5432/db
METADATA_PATH=/path/to/metadata

# Optional (used by adapter if DATABASE_URL not set)
POSTGRES_HOST=localhost
POSTGRES_PORT=5432
POSTGRES_DATABASE=mydb
POSTGRES_USER=user
POSTGRES_PASSWORD=pass
```

## Step 6: Update Route Registration

In `leptos-ui-main/server/src/main.rs`:

```rust
// Initialize adapter
init_graphql_engine().await?;

// Routes remain the same
let app = Router::new()
    .route("/api/graphql", post(graphql_handler))
    // ...
```

## Step 7: Remove Old Crate

```bash
# Remove the old crate directory
rm -rf leptos-ui-main/crates/graphql_sql_engine

# Update workspace Cargo.toml
# Remove "crates/graphql_sql_engine" from members list
```

## Step 8: Test Migration

```bash
cd leptos-ui-main
cargo check
cargo test

# Start server
cargo run --bin server

# Test queries
curl http://localhost:3000/api/graphql \
  -H "Content-Type: application/json" \
  -d '{"query": "{ users { id name } }"}'
```

## Compatibility Notes

### API Changes

| Old (graphql_sql_engine) | New (hasura-graphql-adapter) |
|--------------------------|------------------------------|
| `Engine::new(config)` | `GraphQLAdapter::new(config)` |
| `execute_graphql_with_vars(query, vars, session)` | `execute_graphql(query, vars)` |
| `Session::new("role")` | Built-in admin session (override with `execute_graphql_with_session`) |

### Session/Auth

Old engine required explicit session:
```rust
let session = Session::new("user");
engine.execute_graphql_with_vars(query, vars, &session).await
```

New adapter uses admin by default, override if needed:
```rust
adapter.execute_graphql_with_session(query, vars, Some("user")).await
```

### SQL Helpers Removed

These functions no longer needed:
- `build_pk_where_clause`
- `build_set_clause_typed`
- `data_type_to_pg_cast`
- `json_val_to_sql`

Use GraphQL mutations instead.

## Troubleshooting

### Error: "Failed to read metadata"

Ensure `METADATA_PATH` points to directory containing `metadata.json`.

### Error: "Failed to resolve metadata"

Metadata JSON is invalid. Validate against OpenDDS schema.

### Error: "Direct NDC mode initialization failed"

Check `POSTGRES_DATABASE_URL` and ensure postgres connector config exists at `metadata/postgres/configuration.json`.

### Performance Issues

Enable direct mode (already default in adapter):
```rust
// Adapter enables direct NDC by default
// No HTTP overhead, direct DB connection
```

### Migration Checklist

- [ ] Add `hasura-graphql-adapter` dependency
- [ ] Update `graphql.rs` initialization
- [ ] Update `graphql.rs` handler
- [ ] Create metadata directory
- [ ] Set environment variables
- [ ] Replace SQL helpers with GraphQL mutations
- [ ] Remove `graphql_sql_engine` from workspace
- [ ] Test all GraphQL queries
- [ ] Test all mutations
- [ ] Deploy and verify

## Rollback Plan

If issues arise:

1. Keep old `graphql_sql_engine` crate in separate branch
2. Revert Cargo.toml changes
3. Restore old handler code
4. Redeploy

## Support

- HASURA_DIRECT docs: `HASURA_DIRECT/README.md`
- Adapter docs: `HASURA_DIRECT/crates/hasura-graphql-adapter/README.md`
- OpenDDS spec: https://hasura.io/docs/3.0/open-dds/overview/
