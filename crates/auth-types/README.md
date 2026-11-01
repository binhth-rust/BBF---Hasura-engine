# auth-types

## Chức năng
Định nghĩa các types và structures cho authentication và authorization.

## Nhiệm vụ chính
- Định nghĩa `Session` struct chứa thông tin user/role
- Parse và validate authentication headers
- Cung cấp types cho role-based permissions

## Vai trò với `/graphql`
- Cung cấp **session context** cho mỗi GraphQL request
- Role information được dùng để filter GraphQL schema (role-based visibility)
- Permission checks khi execute GraphQL queries/mutations
- Session variables được dùng trong where clauses và filters
