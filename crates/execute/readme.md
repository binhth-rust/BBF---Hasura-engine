# execute

## Chức năng
Execute query plans bằng cách gọi NDC data connectors và assemble kết quả.

## Nhiệm vụ chính
- Thực thi `ExecutionPlan` từ `plan` crate
- Gửi HTTP requests tới NDC data connectors
- Handle remote joins (fetch data từ nhiều sources và join lại)
- Xử lý plugin hooks (pre-NDC-request, pre-NDC-response)
- Transform NDC responses (`ndc_models::RowSet`) thành GraphQL response format
- Execute remote predicates và remote relationships

## Vai trò với `/graphql`
- **Execution layer** - thực thi GraphQL queries/mutations
- Nhận execution plan → gọi data connectors → trả về data
- Handle subscriptions và streaming responses
- Critical path cho mọi GraphQL request
- Integration với external data sources qua NDC protocol
