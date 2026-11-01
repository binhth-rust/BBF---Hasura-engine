# OpenDD Introspect Server - API Documentation

## Quick Start

### 1. Build and Run Server

```bash
cd opendd-generator
chmod +x run-server.sh
./run-server.sh
```

Server will start at `http://localhost:3007`

### 2. Call Introspect API

```bash
curl -X POST http://localhost:3007/introspect \
  -H "Content-Type: application/json" \
  -d '{
    "connection_uri": "postgresql://flexos_admin:J9a322G340yLbPQ0iA@10.3.16.37:5432/flexos",
    "output_dir": "./static/postgres",
    "generate_metadata": true,
    "include_tables": [],
    "connector_name": "postgres",
    "connector_url": "http://app_core:8080",
    "subgraph": "app",
    "enable_permissions": true,
    "admin_role": "admin",
    "enable_subscriptions": true,
    "polling_interval_ms": 1000
  }' | jq .
```

## API Endpoints

### Health Check

```bash
GET /health
```

**Response:**
```json
{
  "status": "healthy",
  "service": "opendd-introspect-server",
  "version": "0.1.0"
}
```

### Introspect Database

```bash
POST /introspect
```

**Request Body:**

```json
{
  "connection_uri": "postgresql://user:password@host:port/database",
  "output_dir": "./static/postgres",
  "generate_metadata": true,
  "include_tables": [],
  "exclude_tables": [],
  "connector_name": "postgres",
  "connector_url": "http://localhost:8080",
  "subgraph": "app",
  "enable_permissions": true,
  "admin_role": "admin",
  "enable_subscriptions": true,
  "polling_interval_ms": 1000
}
```

**Request Fields:**

| Field | Type | Required | Default | Description |
|-------|------|----------|---------|-------------|
| `connection_uri` | string | ✅ Yes | - | PostgreSQL connection URI |
| `output_dir` | string | No | `./static/postgres` | Output directory for OpenDD file |
| `generate_metadata` | boolean | No | `true` | Generate metadata (reserved) |
| `include_tables` | array | No | `[]` | If not empty, only include these tables |
| `exclude_tables` | array | No | `[]` | Tables to exclude from introspection |
| `connector_name` | string | No | `postgres` | Data connector name in OpenDD |
| `connector_url` | string | No | `http://localhost:8080` | Runtime connector URL |
| `subgraph` | string | No | `app` | Subgraph name in OpenDD |
| `enable_permissions` | boolean | No | `true` | Generate permission objects |
| `admin_role` | string | No | `admin` | Admin role name for permissions |
| `enable_subscriptions` | boolean | No | `true` | Enable GraphQL subscriptions |
| `polling_interval_ms` | number | No | `1000` | Subscription polling interval (ms) |

**Success Response:**

```json
{
  "success": true,
  "message": "Introspection and OpenDD generation completed successfully",
  "opendd_path": "./static/postgres/open_dd.json",
  "graphql_endpoint": "http://localhost:3000/graphql",
  "stats": {
    "scalar_types": 15,
    "object_types": 50,
    "collections": 45,
    "functions": 5,
    "procedures": 0,
    "total_objects": 320,
    "relationships": 35
  }
}
```

**Error Response:**

```json
{
  "success": false,
  "message": "Internal server error",
  "opendd_path": null,
  "graphql_endpoint": null,
  "stats": null,
  "error": "Failed to connect to database: connection refused"
}
```

## What Happens When You Call `/introspect`

The server performs these steps:

### Step 1: Database Introspection 🔍

- Connects to PostgreSQL database
- Reads all tables, columns, data types
- Discovers primary keys and foreign keys
- Extracts functions and procedures
- Collects table/column descriptions

### Step 2: OpenDD Generation 🔨

Generates complete OpenDD configuration:

- ✅ **GraphqlConfig** - Query/Mutation/Subscription setup
- ✅ **DataConnectorLink** - Full connector configuration with embedded schema
- ✅ **ScalarType** - All PostgreSQL scalar types (text, int, uuid, etc.)
- ✅ **DataConnectorScalarRepresentation** - Type mappings
- ✅ **ObjectType** - One per database table with field mappings
- ✅ **BooleanExpressionType** - Filter expressions (WHERE clauses)
- ✅ **OrderByExpression** - Sorting expressions (ORDER BY)
- ✅ **AggregateExpression** - Aggregation expressions (COUNT, SUM, etc.)
- ✅ **Model** - GraphQL queries for each table
- ✅ **Command** - GraphQL mutations for procedures
- ✅ **Relationship** - Foreign key relationships
- ✅ **Permissions** - Role-based access control

### Step 3: File Output 💾

Saves `open_dd.json` to specified output directory:

```bash
./static/postgres/open_dd.json
```

### Step 4: Hasura Deployment 🚀 (Optional)

If `HASURA_ENDPOINT` environment variable is set:

- Deploys OpenDD to Hasura engine
- Returns GraphQL endpoint URL
- Your APIs are immediately available!

## Generated OpenDD Structure

```json
{
  "version": "v3",
  "flags": {},
  "subgraphs": [
    {
      "name": "globals",
      "objects": [
        { "kind": "GraphqlConfig", "..." }
      ]
    },
    {
      "name": "app",
      "objects": [
        { "kind": "DataConnectorLink", "..." },
        { "kind": "ScalarType", "..." },
        { "kind": "ObjectType", "..." },
        { "kind": "Model", "..." },
        { "kind": "BooleanExpressionType", "..." },
        { "kind": "OrderByExpression", "..." },
        { "kind": "AggregateExpression", "..." },
        { "kind": "Relationship", "..." },
        { "kind": "ModelPermissions", "..." }
      ]
    }
  ]
}
```

## Using Generated APIs

After introspection completes, you can immediately use GraphQL APIs:

### Example: Query Users Table

```graphql
query GetUsers {
  users(limit: 10, where: { status: { _eq: "active" } }) {
    id
    name
    email
    createdAt
  }
}
```

### Example: Query with Relationships

```graphql
query GetPostsWithAuthors {
  posts(limit: 5, orderBy: { createdAt: Desc }) {
    id
    title
    content
    author {
      id
      name
      email
    }
  }
}
```

### Example: Aggregation Query

```graphql
query GetUserStats {
  usersAggregate(where: { status: { _eq: "active" } }) {
    _count
    _max {
      createdAt
    }
  }
}
```

### Example: Subscription

```graphql
subscription WatchUsers {
  users(where: { status: { _eq: "active" } }) {
    id
    name
    email
    updatedAt
  }
}
```

## Environment Variables

Configure the server with environment variables:

```bash
export PORT=3007                                    # Server port
export HASURA_ENDPOINT=http://localhost:3000        # Hasura engine URL
export RUST_LOG=info                                # Log level (debug, info, warn, error)
```

## Docker Deployment

### Build Docker Image

```dockerfile
FROM rust:1.75 as builder
WORKDIR /app
COPY . .
RUN cargo build --release --bin introspect-server

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y libssl3 ca-certificates && rm -rf /var/lib/apt/lists/*
COPY --from=builder /app/target/release/introspect-server /usr/local/bin/
EXPOSE 3007
CMD ["introspect-server"]
```

### Run with Docker Compose

```yaml
services:
  introspect-server:
    build: .
    ports:
      - "3007:3007"
    environment:
      PORT: 3007
      HASURA_ENDPOINT: http://hasura:3000
      RUST_LOG: info
    depends_on:
      - postgres
      - hasura
```

## Complete Example

### 1. Start Server

```bash
cd opendd-generator
cargo build --release --bin introspect-server
PORT=3007 HASURA_ENDPOINT=http://localhost:3000 ./target/release/introspect-server
```

Output:
```
🚀 OpenDD Introspect Server starting...
📍 Listening on: http://0.0.0.0:3007
🏥 Health check: http://0.0.0.0:3007/health
🔍 Introspect endpoint: POST http://0.0.0.0:3007/introspect
🎯 Hasura endpoint: http://localhost:3000
```

### 2. Call Introspect API

```bash
curl -X POST http://localhost:3007/introspect \
  -H "Content-Type: application/json" \
  -d '{
    "connection_uri": "postgresql://user:pass@localhost:5432/mydb",
    "connector_name": "postgres",
    "connector_url": "http://localhost:8080"
  }' | jq .
```

Server logs:
```
📥 Received introspect request for: postgresql://user:***@localhost:5432/mydb
🔍 Step 1: Introspecting PostgreSQL database...
✅ Database introspected successfully:
   - Scalar types: 15
   - Object types: 50
   - Collections: 45
   - Functions: 5
   - Procedures: 0
🔨 Step 2: Generating OpenDD configuration...
✅ OpenDD generated: 320 total objects
💾 Step 3: Saving OpenDD configuration...
✅ OpenDD saved to: ./static/postgres/open_dd.json
🚀 Step 4: Deploying to Hasura engine...
✅ Deployed to Hasura successfully
🎉 Introspection completed successfully!
📊 Stats: 320 objects generated
```

Response:
```json
{
  "success": true,
  "message": "Introspection and OpenDD generation completed successfully",
  "opendd_path": "./static/postgres/open_dd.json",
  "graphql_endpoint": "http://localhost:3000/graphql",
  "stats": {
    "scalar_types": 15,
    "object_types": 50,
    "collections": 45,
    "functions": 5,
    "procedures": 0,
    "total_objects": 320,
    "relationships": 35
  }
}
```

### 3. Use GraphQL APIs

```bash
curl -X POST http://localhost:3000/graphql \
  -H "Content-Type: application/json" \
  -d '{
    "query": "{ users(limit: 10) { id name email } }"
  }' | jq .
```

## Troubleshooting

### Connection Failed

```
Error: Failed to connect to PostgreSQL: connection refused
```

**Solution:** Check database is running and connection URI is correct.

### Permission Denied

```
Error: permission denied for schema public
```

**Solution:** Ensure database user has read permissions on public schema.

### No Tables Found

```
Stats: 0 object types, 0 collections
```

**Solution:** Check `include_tables` / `exclude_tables` filters, or verify tables exist in `public` schema.

### Hasura Deployment Failed

```
Warning: Failed to deploy to Hasura: connection refused
```

**Solution:** This is a warning, not an error. OpenDD file is still generated. Check `HASURA_ENDPOINT` is correct.

## Advanced Usage

### Include Only Specific Tables

```json
{
  "connection_uri": "postgresql://...",
  "include_tables": ["users", "posts", "comments"]
}
```

### Exclude System Tables

```json
{
  "connection_uri": "postgresql://...",
  "exclude_tables": ["migrations", "schema_migrations", "_prisma_migrations"]
}
```

### Custom Permissions Role

```json
{
  "connection_uri": "postgresql://...",
  "enable_permissions": true,
  "admin_role": "superadmin"
}
```

### Disable Subscriptions

```json
{
  "connection_uri": "postgresql://...",
  "enable_subscriptions": false
}
```

## Performance Tips

1. **Large Databases**: Use `include_tables` to limit introspection scope
2. **Fast Iteration**: Keep `enable_permissions: false` during development
3. **Network Latency**: Increase `polling_interval_ms` for slow networks

## Architecture

```
┌─────────────┐      ┌──────────────────┐      ┌──────────────┐
│   Client    │─────▶│ Introspect Server│─────▶│  PostgreSQL  │
│  (curl/app) │      │  (Port 3007)     │      │  Database    │
└─────────────┘      └──────────────────┘      └──────────────┘
                              │
                              │ Generate OpenDD
                              ▼
                     ┌──────────────────┐
                     │  open_dd.json    │
                     │  (Full Config)   │
                     └──────────────────┘
                              │
                              │ Deploy (Optional)
                              ▼
                     ┌──────────────────┐
                     │  Hasura Engine   │
                     │  GraphQL APIs    │
                     └──────────────────┘
```

## Next Steps

After successful introspection:

1. ✅ **Generated OpenDD**: Check `./static/postgres/open_dd.json`
2. ✅ **GraphQL APIs**: Test at `http://localhost:3000/graphql`
3. ✅ **GraphQL Playground**: Open in browser for interactive queries
4. ✅ **Customize**: Edit OpenDD for fine-grained control
5. ✅ **Deploy**: Use generated config in production

## Summary

The `/introspect` API provides:

- 🚀 **One-click setup**: From database to GraphQL APIs in seconds
- 🔄 **Full automation**: No manual OpenDD writing required
- 📊 **Complete coverage**: All tables, relationships, types, permissions
- 🎯 **Production-ready**: Generated config follows Hasura best practices
- 🔌 **Flexible**: Customize via request parameters

**Result:** After calling the API, you have a complete Hasura DDN setup with all GraphQL APIs ready to use!
