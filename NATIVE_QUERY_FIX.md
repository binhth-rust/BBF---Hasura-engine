# Native Query Field Mapping Fix

## Problem

Native queries return snake_case column names (e.g., `created_at`, `created_by`) from the database, but GraphQL expects camelCase field names (e.g., `createdAt`, `createdBy`). This causes the connector to fail with:

```
Column 'createdAt' not found in collection 'persons_search_persons'
```

## Root Cause

The NDC connector's translation layer (`query-engine/translation/src/translation/helpers.rs`) performs a direct lookup when resolving column names:

```rust
FieldsInfo::NativeQuery { name, info } => info
    .columns
    .get(column_name)  // Direct lookup: "createdAt" in map with "created_at" keys
    .map(|column_info| ColumnInfo {
        name: sql::ast::ColumnName(column_info.name.clone()),
        r#type: column_info.r#type.clone(),
    })
    .ok_or_else(|| {
        Error::ColumnNotFoundInCollection(column_name.clone(), name.as_str().into())
    })
```

The problem occurs because:
1. GraphQL sends field names as `createdAt` (camelCase)
2. NDC configuration stores columns with keys like `created_at` (snake_case)
3. The lookup fails: `columns.get("createdAt")` finds nothing

## Solution

Modified the introspection process to store native query columns with **camelCase keys** while preserving the **snake_case database column name** in the `name` field:

### Before (broken):
```json
{
  "columns": {
    "created_at": {
      "name": "created_at",
      "type": { "scalarType": "timestamptz" },
      "nullable": "nullable"
    }
  }
}
```

### After (fixed):
```json
{
  "columns": {
    "createdAt": {
      "name": "created_at",
      "type": { "scalarType": "timestamptz" },
      "nullable": "nullable"
    }
  }
}
```

This allows:
1. GraphQL sends: `createdAt`
2. Lookup succeeds: `columns["createdAt"]` → found
3. SQL uses correct column: `column_info.name = "created_at"`

## Changed Files

### `crates/engine/src/routes/introspect_native_queries_simple.rs`

```rust
// KEY: Use camelCase keys (matching GraphQL field names) so translation layer can find them
// VALUE: Keep snake_case in "name" field for actual SQL column reference
let columns_map: serde_json::Map<String, serde_json::Value> = nq
    .columns
    .iter()
    .map(|c| {
        let graphql_field_name = to_camel_case(&c.name);  // Key = camelCase for GraphQL
        (
            graphql_field_name,
            serde_json::json!({
                "name": c.name,  // Actual database column name (snake_case)
                "type": { "scalarType": c.scalar_type },
                "nullable": if c.nullable { "nullable" } else { "nonNullable" }
            }),
        )
    })
    .collect();
```

## Testing

### Automatic Test
Run the test script:
```bash
./test_native_query_fix.sh
```

### Manual Test

1. Start the engine:
```bash
CONNECTION_URI="postgresql://postgres:password@localhost:5432/postgres" \
./target/release/engine \
  --metadata-path ./static/metadata_generated/metadata.json \
  --port 3000 \
  --enable-direct-ndc \
  --expose-internal-errors
```

2. Introspect native queries:
```bash
curl -X POST http://localhost:3000/introspect-native-queries \
  -H "Content-Type: application/json" \
  -d '{
    "config_dir": "./connector/ndc-postgres",
    "connection_uri": "postgresql://postgres:password@localhost:5432/postgres"
  }'
```

3. Test GraphQL query with camelCase fields:
```bash
curl -X POST http://localhost:3000/graphql \
  -H "Content-Type: application/json" \
  -H "x-hasura-role: admin" \
  -d '{
    "query": "{ personsSearchPersons(args: {custodianId: \"1\", limit: \"1\"}) { createdAt createdBy custodianId dataStatus } }"
  }'
```

Expected: Query succeeds and returns data
Before fix: `Error: Column 'createdAt' not found`

## Architecture

```
┌─────────────┐        ┌──────────────┐        ┌─────────────┐
│   GraphQL   │        │     NDC      │        │  PostgreSQL │
│   Client    │        │  Connector   │        │  Database   │
└──────┬──────┘        └──────┬───────┘        └──────┬──────┘
       │                      │                       │
       │  { createdAt }       │                       │
       │─────────────────────>│                       │
       │  (camelCase)         │                       │
       │                      │                       │
       │              lookup_column("createdAt")      │
       │                columns["createdAt"]          │
       │                      │                       │
       │                found: {                      │
       │                  name: "created_at",         │
       │                  type: ...                   │
       │                }     │                       │
       │                      │                       │
       │                      │  SELECT created_at    │
       │                      │─────────────────────>│
       │                      │  (snake_case)         │
       │                      │                       │
       │                      │<─────────────────────│
       │<─────────────────────│  { created_at: ... }  │
       │  { createdAt: ... }  │                       │
       │  (mapped back)       │                       │
```

## Impact

- **Scope**: Only affects native queries
- **Breaking change**: No (backwards compatible if re-introspected)
- **Tables**: Unaffected (already use separate field mapping mechanism)
- **Migration**: Requires re-running native query introspection

## Related

- Issue: GraphQL error "Column 'createdAt' not found in collection"
- OpenDD metadata already has `fieldMapping`: `createdAt → created_at`
- This fix makes NDC configuration consistent with OpenDD expectations
