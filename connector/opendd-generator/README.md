# OpenDD Generator

Automatically generate Hasura DDN OpenDD (Open Data Domain) configuration from NDC (Native Data Connector) `/introspect` API.

## Overview

This tool introspects an NDC connector and generates a complete OpenDD v3 configuration including:

- ✅ **DataConnectorLink** - Connector configuration with full schema
- ✅ **ScalarTypes** - All scalar types with GraphQL mappings
- ✅ **ObjectTypes** - Object type definitions with field mappings
- ✅ **Models** - Collection-based models with filtering, ordering, and aggregation
- ✅ **Commands** - Functions and procedures as GraphQL queries/mutations
- ✅ **BooleanExpressions** - Filter expressions for each model
- ✅ **OrderByExpressions** - Ordering expressions for each model
- ✅ **AggregateExpressions** - Aggregation expressions for each model
- ✅ **Relationships** - Foreign key relationships
- ✅ **Permissions** - Optional role-based permissions (Model, Command, Type)
- ✅ **Subscriptions** - Optional GraphQL subscriptions with polling

## Features

### Comprehensive OpenDD Generation

The generator creates a complete, production-ready OpenDD configuration from NDC schema:

1. **Automatic Type Mapping**: Converts NDC types to OpenDD types with proper nullability and array handling
2. **Field Name Conversion**: Converts snake_case database fields to camelCase/PascalCase GraphQL names
3. **Relationship Discovery**: Automatically generates relationships from foreign key constraints
4. **Expression Types**: Creates filter, order by, and aggregate expressions for each model
5. **GraphQL Configuration**: Sets up query, mutation, and subscription root types
6. **Permission Templates**: Generates permission structures for admin role access

### Supported NDC Schema Elements

- **Scalar Types**: All NDC scalar types with aggregate functions and comparison operators
- **Object Types**: Complex types with nested fields and arguments
- **Collections**: Database tables/collections exposed as GraphQL models
- **Functions**: Read-only operations exposed as GraphQL queries
- **Procedures**: Write operations exposed as GraphQL mutations
- **Foreign Keys**: Relationships between collections
- **Uniqueness Constraints**: Unique identifiers for models

## Installation

```bash
cd opendd-generator
cargo build --release
```

The binary will be available at `target/release/opendd-generator`.

## Usage

### Basic Usage

```bash
./opendd-generator \
  --introspect-url "http://localhost:8080/schema" \
  --connector-name "postgres" \
  --connector-url "http://localhost:8080" \
  --output "open_dd.json"
```

### Full Options

```bash
./opendd-generator \
  --introspect-url "http://localhost:8080/schema" \
  --connector-name "postgres" \
  --connector-url "http://localhost:8080" \
  --output "open_dd.json" \
  --subgraph "app" \
  --enable-permissions \
  --admin-role "admin" \
  --enable-subscriptions \
  --polling-interval-ms 1000
```

### CLI Options

| Option | Short | Description | Default |
|--------|-------|-------------|---------|
| `--introspect-url` | `-i` | NDC connector introspect URL | *Required* |
| `--connector-name` | `-n` | Data connector name | `connector` |
| `--connector-url` | `-u` | Data connector runtime URL | *Required* |
| `--output` | `-o` | Output file path | `open_dd.json` |
| `--subgraph` | `-s` | Subgraph name | `app` |
| `--enable-permissions` | | Enable permissions generation | `false` |
| `--admin-role` | | Admin role name for permissions | `admin` |
| `--enable-subscriptions` | | Enable subscriptions | `true` |
| `--polling-interval-ms` | | Subscription polling interval | `1000` |

## Example: PostgreSQL Connector

### 1. Start PostgreSQL NDC Connector

```bash
docker run -d \
  -e CONNECTION_URI="postgresql://user:pass@localhost:5432/mydb" \
  -p 8080:8080 \
  hasura/ndc-postgres:latest
```

### 2. Generate OpenDD Configuration

```bash
./opendd-generator \
  --introspect-url "http://localhost:8080/schema" \
  --connector-name "postgres" \
  --connector-url "http://localhost:8080" \
  --output "postgres_opendd.json" \
  --enable-permissions \
  --admin-role "admin"
```

### 3. Output

```
🔍 Introspecting NDC connector at: http://localhost:8080/schema
✅ Schema fetched successfully
   - Scalar types: 25
   - Object types: 50
   - Collections: 30
   - Functions: 10
   - Procedures: 15

🔨 Generating OpenDD configuration...
✅ OpenDD configuration generated successfully
   Output: postgres_opendd.json

📊 Generated objects:
   Subgraph 'globals': 1 objects
   Subgraph 'app': 245 objects
```

## Generated OpenDD Structure

The generator produces the following structure:

```json
{
  "version": "v3",
  "flags": {},
  "subgraphs": [
    {
      "name": "globals",
      "objects": [
        {
          "kind": "GraphqlConfig",
          "version": "v1",
          "definition": { /* GraphQL configuration */ }
        }
      ]
    },
    {
      "name": "app",
      "objects": [
        {
          "kind": "DataConnectorLink",
          "version": "v1",
          "definition": { /* Connector link with full schema */ }
        },
        {
          "kind": "ScalarType",
          "version": "v1",
          "definition": { /* Scalar type definitions */ }
        },
        {
          "kind": "ObjectType",
          "version": "v1",
          "definition": { /* Object type with field mappings */ }
        },
        {
          "kind": "BooleanExpressionType",
          "version": "v1",
          "definition": { /* Filter expressions */ }
        },
        {
          "kind": "OrderByExpression",
          "version": "v1",
          "definition": { /* Order by expressions */ }
        },
        {
          "kind": "AggregateExpression",
          "version": "v1",
          "definition": { /* Aggregate expressions */ }
        },
        {
          "kind": "Model",
          "version": "v2",
          "definition": { /* Model with queries and subscriptions */ }
        },
        {
          "kind": "Command",
          "version": "v1",
          "definition": { /* Function/Procedure as command */ }
        },
        {
          "kind": "Relationship",
          "version": "v1",
          "definition": { /* Foreign key relationship */ }
        },
        {
          "kind": "ModelPermissions",
          "version": "v1",
          "definition": { /* Model permissions */ }
        }
      ]
    }
  ]
}
```

## OpenDD Template Reference

### Complete Template Structure

The generator uses the following OpenDD v3 template:

```json
{
  "version": "v3",
  "flags": {},
  "subgraphs": [
    {
      "name": "globals",
      "objects": [
        {
          "kind": "GraphqlConfig",
          "version": "v1",
          "definition": {
            "query": {
              "rootOperationTypeName": "Query",
              "argumentsInput": { "fieldName": "args" },
              "limitInput": { "fieldName": "limit" },
              "offsetInput": { "fieldName": "offset" },
              "filterInput": {
                "fieldName": "where",
                "operatorNames": { "and": "_and", "or": "_or", "not": "_not" }
              },
              "orderByInput": {
                "fieldName": "orderBy",
                "enumDirectionValues": { "asc": "Asc", "desc": "Desc" },
                "enumTypeNames": [
                  { "directions": ["Asc", "Desc"], "typeName": "OrderBy" }
                ]
              }
            },
            "mutation": { "rootOperationTypeName": "Mutation" },
            "subscription": null,
            "apolloFederation": null
          }
        }
      ]
    },
    {
      "name": "app",
      "objects": []
    }
  ]
}
```

## Type Conversion

The generator applies the following conversions:

### NDC to OpenDD Type Mapping

| NDC Type | OpenDD Type | Notes |
|----------|-------------|-------|
| `Named { name }` | Direct name | Preserves type name |
| `Nullable { underlying }` | `Type` (no suffix) | Nullability in type string |
| `Array { element }` | `[Type]` | Array notation |
| `Predicate { object }` | `ObjectBoolExp` | Filter expression type |

### Naming Conventions

| Context | Conversion | Example |
|---------|-----------|---------|
| Database field | snake_case → camelCase | `user_id` → `userId` |
| Object type | snake_case → PascalCase | `user_profile` → `UserProfile` |
| GraphQL type | Remove `_` + PascalCase | `string_1` → `String1` |
| Model name | PascalCase | `users` → `Users` |
| Query field | camelCase | `get_users` → `getUsers` |

## Advanced Features

### Relationship Generation

The generator automatically creates relationships from foreign key constraints:

```json
{
  "kind": "Relationship",
  "version": "v1",
  "definition": {
    "name": "author",
    "source": "Posts",
    "target": {
      "model": {
        "name": "Users",
        "relationshipType": "Object"
      }
    },
    "mapping": [
      {
        "source": { "field": "authorId" },
        "target": { "field": "id" }
      }
    ]
  }
}
```

### Subscription Configuration

Models are generated with subscription support:

```json
{
  "subscription": {
    "rootField": "users",
    "pollingIntervalMs": 1000
  }
}
```

### Permission Templates

When `--enable-permissions` is set:

```json
{
  "kind": "ModelPermissions",
  "version": "v1",
  "definition": {
    "modelName": "Users",
    "permissions": [
      {
        "role": "admin",
        "select": { "filter": null }
      }
    ]
  }
}
```

## Development

### Project Structure

```
opendd-generator/
├── src/
│   ├── main.rs              # CLI entry point
│   ├── ndc_types.rs         # NDC schema type definitions
│   ├── opendd_types.rs      # OpenDD type definitions
│   └── generator.rs         # Core generation logic
├── Cargo.toml               # Dependencies
├── README.md                # This file
└── template.json            # Base template
```

### Build and Test

```bash
# Build
cargo build

# Build release
cargo build --release

# Run tests
cargo test

# Run with logging
RUST_LOG=debug cargo run -- \
  --introspect-url "http://localhost:8080/schema" \
  --connector-url "http://localhost:8080" \
  --connector-name "test"
```

## Troubleshooting

### Connection Issues

If introspection fails:

```bash
# Test the introspect endpoint
curl http://localhost:8080/schema

# Check connector logs
docker logs <connector-container>
```

### Type Mapping Issues

The generator assumes standard NDC v0.2 schema format. If you encounter type mapping errors:

1. Verify your connector's schema version
2. Check that all referenced types exist in the schema
3. Review the NDC specification at https://hasura.github.io/ndc-spec/

### Permission Errors

If generated permissions don't match your requirements:

1. Use `--enable-permissions=false` to disable auto-generation
2. Manually add permission objects after generation
3. Customize the `admin_role` parameter

## Limitations

Current limitations:

1. **Field-level permissions**: Generates type-level permissions only
2. **Complex relationships**: Only handles simple foreign key relationships
3. **Custom scalars**: Uses default scalar representations
4. **Validation rules**: No validation constraint generation
5. **Apollo Federation**: Federation configuration not generated

## Contributing

Contributions welcome! Areas for improvement:

- [ ] Field-level permission inference
- [ ] Complex relationship detection (many-to-many, self-referential)
- [ ] Custom scalar type mappings
- [ ] Validation constraint generation
- [ ] Apollo Federation support
- [ ] Incremental updates (diff-based generation)
- [ ] Multi-connector support in single OpenDD
- [ ] GraphQL schema import (in addition to NDC introspect)

## License

MIT

## Related Resources

- [Hasura DDN Documentation](https://hasura.io/docs/3.0/)
- [OpenDD Specification](https://hasura.io/docs/3.0/open-dd/)
- [NDC Specification](https://hasura.github.io/ndc-spec/)
- [NDC PostgreSQL Connector](https://github.com/hasura/ndc-postgres)
