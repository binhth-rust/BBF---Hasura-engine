# plan

## Chức năng
Transform GraphQL IR thành execution plan để gửi tới NDC data connectors.

## Nhiệm vụ chính
- Convert GraphQL IR (từ `graphql-ir`) → NDC query structure
- Plan relationship fetches và remote joins
- Apply filters, ordering, pagination theo GraphQL query
- Handle argument presets và permissions
- Generate query execution strategy
- Turn OpenDD IR + resolved metadata → `plan-types` structures

## Vai trò với `/graphql`
- **Query planning layer** - chuyển GraphQL query thành NDC requests
- Nhận GraphQL IR từ `graphql-ir` crate
- Output là `ExecutionPlan` để `execute` crate thực thi
- Optimize query execution (push-down filters, join strategy)
- Critical cho performance của GraphQL API
