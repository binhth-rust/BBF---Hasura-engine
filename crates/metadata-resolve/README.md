# metadata-resolve

## Chức năng
Resolve và validate metadata từ Open DDS, xây dựng các cấu trúc dữ liệu đã được resolved và validated.

## Nhiệm vụ chính
- Parse và validate toàn bộ metadata configuration
- Resolve relationships giữa các entities (models, types, commands)
- Validate permissions, data connector configurations
- Build ra `Metadata` object đã được fully resolved và validated

## Vai trò với `/graphql`
- **Core metadata layer** - xử lý metadata trước khi build GraphQL schema
- Kiểm tra tính hợp lệ của relationships, permissions, types
- Cung cấp resolved metadata cho `graphql-schema` để generate GraphQL schema
- Đảm bảo metadata nhất quán và có thể thực thi được
