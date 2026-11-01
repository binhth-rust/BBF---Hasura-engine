# engine

## Chức năng
Main entry point - HTTP server và orchestration của toàn bộ request lifecycle.

## Nhiệm vụ chính
- Setup HTTP server với axum
- Route handling cho `/graphql`, `/v1/explain`, health checks
- Load và resolve metadata at startup
- Coordinate request flow: parse → validate → plan → execute
- Middleware: tracing, CORS, authentication
- State management và configuration

## Vai trò với `/graphql`
- **Top-level orchestrator** cho GraphQL API
- `/graphql` endpoint handler: nhận HTTP POST request
- Parse GraphQL query → validate schema → generate IR → plan → execute
- Integrate tất cả các crates khác: metadata-resolve, graphql-*, plan, execute
- Return GraphQL response (JSON) về client
- Entry point cho mọi GraphQL request
