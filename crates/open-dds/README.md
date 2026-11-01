# open-dds

## Chức năng
Định nghĩa Open Data Definition Specification - schema metadata cho toàn bộ hệ thống.

## Nhiệm vụ chính
- Định nghĩa các struct/type cho metadata (Models, Types, Commands, Relationships, Permissions)
- Validation và serialization/deserialization của metadata JSON
- Cung cấp các type definitions cơ bản cho toàn bộ engine

## Vai trò với `/graphql`
- Là **foundation layer** - định nghĩa cấu trúc dữ liệu metadata mà GraphQL schema sẽ được build từ đó
- Không xử lý GraphQL trực tiếp, nhưng metadata từ crate này quyết định GraphQL schema sẽ có những gì
- Input cho quá trình resolve metadata → build GraphQL schema
