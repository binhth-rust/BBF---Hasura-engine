# plan-types

## Chức năng
Định nghĩa các types cho execution plan (data structures cho query planning).

## Nhiệm vụ chính
- Định nghĩa `ExecutionPlan`, `QueryExecutionPlan`, `MutationExecutionPlan`
- Types cho NDC (Native Data Connector) requests
- Serializable representations của execution plans
- Tránh circular dependencies giữa các crates

## Vai trò với `/graphql`
- Chứa **IR (Intermediate Representation) types** sau khi plan GraphQL query
- Bridge giữa GraphQL IR và NDC execution
- Execution plan được serialize để gửi tới data connectors
- Dùng trong query explain (`/v1/explain`) để show execution strategy
