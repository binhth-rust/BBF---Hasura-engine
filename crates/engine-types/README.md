# engine-types

## Chức năng
Common types và utilities được dùng xuyên suốt engine (HTTP types, shared structures).

## Nhiệm vụ chính
- Định nghĩa HTTP-related types (headers, request/response)
- Shared utility types cho nhiều crates
- Integration với axum và reqwest
- Global types không thuộc về crate cụ thể nào

## Vai trò với `/graphql`
- Cung cấp **HTTP infrastructure types** cho GraphQL endpoint
- Request/response handling structures
- Không chứa GraphQL logic nhưng hỗ trợ HTTP layer phục vụ GraphQL API
