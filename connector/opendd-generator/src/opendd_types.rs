use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenDD {
    pub version: String,
    #[serde(default)]
    pub flags: HashMap<String, Value>,
    pub subgraphs: Vec<Subgraph>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Subgraph {
    pub name: String,
    pub objects: Vec<Object>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum Object {
    GraphqlConfig {
        version: String,
        definition: GraphqlConfigDefinition,
    },
    DataConnectorLink {
        version: String,
        definition: DataConnectorLinkDefinition,
    },
    ScalarType {
        version: String,
        definition: ScalarTypeDefinition,
    },
    DataConnectorScalarRepresentation {
        version: String,
        definition: DataConnectorScalarRepresentationDefinition,
    },
    ObjectType {
        version: String,
        definition: ObjectTypeDefinition,
    },
    BooleanExpressionType {
        version: String,
        definition: BooleanExpressionTypeDefinition,
    },
    AggregateExpression {
        version: String,
        definition: AggregateExpressionDefinition,
    },
    OrderByExpression {
        version: String,
        definition: OrderByExpressionDefinition,
    },
    Model {
        version: String,
        definition: ModelDefinition,
    },
    ModelPermissions {
        version: String,
        definition: ModelPermissionsDefinition,
    },
    Command {
        version: String,
        definition: CommandDefinition,
    },
    CommandPermissions {
        version: String,
        definition: CommandPermissionsDefinition,
    },
    TypePermissions {
        version: String,
        definition: TypePermissionsDefinition,
    },
    Relationship {
        version: String,
        definition: RelationshipDefinition,
    },
}

// GraphQL Config
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphqlConfigDefinition {
    pub query: GraphqlQueryConfig,
    pub mutation: GraphqlMutationConfig,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subscription: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(rename = "apolloFederation")]
    pub apollo_federation: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphqlQueryConfig {
    #[serde(rename = "rootOperationTypeName")]
    pub root_operation_type_name: String,
    #[serde(rename = "argumentsInput")]
    pub arguments_input: FieldNameConfig,
    #[serde(rename = "limitInput")]
    pub limit_input: FieldNameConfig,
    #[serde(rename = "offsetInput")]
    pub offset_input: FieldNameConfig,
    #[serde(rename = "filterInput")]
    pub filter_input: FilterInputConfig,
    #[serde(rename = "orderByInput")]
    pub order_by_input: OrderByInputConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FieldNameConfig {
    #[serde(rename = "fieldName")]
    pub field_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilterInputConfig {
    #[serde(rename = "fieldName")]
    pub field_name: String,
    #[serde(rename = "operatorNames")]
    pub operator_names: OperatorNames,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OperatorNames {
    pub and: String,
    pub or: String,
    pub not: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderByInputConfig {
    #[serde(rename = "fieldName")]
    pub field_name: String,
    #[serde(rename = "enumDirectionValues")]
    pub enum_direction_values: EnumDirectionValues,
    #[serde(rename = "enumTypeNames")]
    pub enum_type_names: Vec<EnumTypeName>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnumDirectionValues {
    pub asc: String,
    pub desc: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnumTypeName {
    pub directions: Vec<String>,
    #[serde(rename = "typeName")]
    pub type_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphqlMutationConfig {
    #[serde(rename = "rootOperationTypeName")]
    pub root_operation_type_name: String,
}

// DataConnectorLink
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DataConnectorLinkDefinition {
    pub name: String,
    pub url: UrlConfig,
    #[serde(default)]
    pub headers: HashMap<String, Value>,
    pub schema: DataConnectorSchema,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UrlConfig {
    #[serde(rename = "readWriteUrls")]
    pub read_write_urls: ReadWriteUrls,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadWriteUrls {
    pub read: UrlValue,
    pub write: UrlValue,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UrlValue {
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DataConnectorSchema {
    pub version: String,
    pub schema: Value, // Full NDC schema
}

// ScalarType
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScalarTypeDefinition {
    pub name: String,
    pub graphql: GraphqlTypeName,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphqlTypeName {
    #[serde(rename = "typeName")]
    pub type_name: String,
}

// DataConnectorScalarRepresentation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DataConnectorScalarRepresentationDefinition {
    #[serde(rename = "dataConnectorName")]
    pub data_connector_name: String,
    #[serde(rename = "dataConnectorScalarType")]
    pub data_connector_scalar_type: String,
    pub representation: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graphql: Option<GraphqlScalarConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphqlScalarConfig {
    #[serde(rename = "comparisonExpressionTypeName")]
    pub comparison_expression_type_name: String,
}

// ObjectType
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObjectTypeDefinition {
    pub name: String,
    pub fields: Vec<ObjectField>,
    #[serde(rename = "globalIdFields", skip_serializing_if = "Option::is_none")]
    pub global_id_fields: Option<Vec<String>>,
    pub graphql: ObjectTypeGraphqlConfig,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(rename = "dataConnectorTypeMapping")]
    pub data_connector_type_mapping: Vec<DataConnectorTypeMapping>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObjectField {
    pub name: String,
    #[serde(rename = "type")]
    pub field_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deprecated: Option<Value>,
    #[serde(default)]
    pub arguments: Vec<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObjectTypeGraphqlConfig {
    #[serde(rename = "typeName")]
    pub type_name: String,
    #[serde(rename = "inputTypeName")]
    pub input_type_name: String,
    #[serde(rename = "apolloFederation", skip_serializing_if = "Option::is_none")]
    pub apollo_federation: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DataConnectorTypeMapping {
    #[serde(rename = "dataConnectorName")]
    pub data_connector_name: String,
    #[serde(rename = "dataConnectorObjectType")]
    pub data_connector_object_type: String,
    #[serde(rename = "fieldMapping")]
    pub field_mapping: HashMap<String, FieldMapping>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FieldMapping {
    pub column: ColumnMapping,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColumnMapping {
    pub name: String,
    #[serde(rename = "argumentMapping", skip_serializing_if = "Option::is_none")]
    pub argument_mapping: Option<Value>,
}

// BooleanExpressionType
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BooleanExpressionTypeDefinition {
    pub name: String,
    pub operand: BooleanExpressionOperand,
    #[serde(rename = "logicalOperators")]
    pub logical_operators: LogicalOperators,
    #[serde(rename = "isNull")]
    pub is_null: IsNullConfig,
    pub graphql: BooleanExpressionGraphqlConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BooleanExpressionOperand {
    pub object: BooleanExpressionObject,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BooleanExpressionObject {
    #[serde(rename = "type")]
    pub object_type: String,
    #[serde(rename = "comparableFields")]
    pub comparable_fields: Vec<ComparableField>,
    #[serde(rename = "comparableRelationships")]
    pub comparable_relationships: Vec<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComparableField {
    #[serde(rename = "fieldName")]
    pub field_name: String,
    #[serde(rename = "booleanExpressionType")]
    pub boolean_expression_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogicalOperators {
    pub enable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IsNullConfig {
    pub enable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BooleanExpressionGraphqlConfig {
    #[serde(rename = "typeName")]
    pub type_name: String,
}

// AggregateExpression
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AggregateExpressionDefinition {
    pub name: String,
    pub operand: AggregateExpressionOperand,
    pub count: CountConfig,
    #[serde(rename = "countDistinct", skip_serializing_if = "Option::is_none")]
    pub count_distinct: Option<Value>,
    pub graphql: AggregateExpressionGraphqlConfig,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AggregateExpressionOperand {
    pub object: AggregateExpressionObject,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AggregateExpressionObject {
    #[serde(rename = "aggregatedType")]
    pub aggregated_type: String,
    #[serde(rename = "aggregatableFields")]
    pub aggregatable_fields: Vec<AggregatableField>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AggregatableField {
    #[serde(rename = "fieldName")]
    pub field_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(rename = "aggregateExpression")]
    pub aggregate_expression: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CountConfig {
    pub enable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(rename = "returnType")]
    pub return_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AggregateExpressionGraphqlConfig {
    #[serde(rename = "selectTypeName")]
    pub select_type_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deprecated: Option<Value>,
}

// OrderByExpression
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderByExpressionDefinition {
    pub name: String,
    pub operand: OrderByExpressionOperand,
    pub graphql: OrderByExpressionGraphqlConfig,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderByExpressionOperand {
    pub object: OrderByExpressionObject,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderByExpressionObject {
    #[serde(rename = "orderedType")]
    pub ordered_type: String,
    #[serde(rename = "orderableFields")]
    pub orderable_fields: Vec<OrderableField>,
    #[serde(rename = "orderableRelationships")]
    pub orderable_relationships: Vec<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderableField {
    #[serde(rename = "fieldName")]
    pub field_name: String,
    #[serde(rename = "orderByExpression")]
    pub order_by_expression: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderByExpressionGraphqlConfig {
    #[serde(rename = "expressionTypeName")]
    pub expression_type_name: String,
}

// Model
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelDefinition {
    pub name: String,
    #[serde(rename = "objectType")]
    pub object_type: String,
    #[serde(rename = "globalIdSource")]
    pub global_id_source: bool,
    #[serde(default)]
    pub arguments: Vec<ModelArgument>,
    pub source: ModelSource,
    #[serde(rename = "filterExpressionType")]
    pub filter_expression_type: String,
    #[serde(rename = "orderByExpression")]
    pub order_by_expression: String,
    #[serde(rename = "aggregateExpression")]
    pub aggregate_expression: String,
    #[serde(rename = "uniqueIdentifiers", skip_serializing_if = "Option::is_none")]
    pub unique_identifiers: Option<Vec<Value>>,
    pub graphql: ModelGraphqlConfig,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelArgument {
    pub name: String,
    #[serde(rename = "type")]
    pub argument_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelSource {
    #[serde(rename = "dataConnectorName")]
    pub data_connector_name: String,
    pub collection: String,
    #[serde(rename = "argumentMapping", default)]
    pub argument_mapping: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelGraphqlConfig {
    #[serde(rename = "selectUniques")]
    pub select_uniques: Vec<Value>,
    #[serde(rename = "selectMany")]
    pub select_many: SelectManyConfig,
    #[serde(rename = "argumentsInputType")]
    pub arguments_input_type: String,
    #[serde(rename = "apolloFederation", skip_serializing_if = "Option::is_none")]
    pub apollo_federation: Option<Value>,
    #[serde(rename = "filterInputTypeName")]
    pub filter_input_type_name: String,
    pub aggregate: AggregateConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SelectManyConfig {
    #[serde(rename = "queryRootField")]
    pub query_root_field: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deprecated: Option<Value>,
    pub subscription: SubscriptionConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubscriptionConfig {
    #[serde(rename = "rootField")]
    pub root_field: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deprecated: Option<Value>,
    #[serde(rename = "pollingIntervalMs")]
    pub polling_interval_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AggregateConfig {
    #[serde(rename = "queryRootField")]
    pub query_root_field: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deprecated: Option<Value>,
    pub subscription: SubscriptionConfig,
}

// Command
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandDefinition {
    pub name: String,
    #[serde(rename = "outputType")]
    pub output_type: String,
    #[serde(default)]
    pub arguments: Vec<ModelArgument>,
    pub source: CommandSource,
    pub graphql: CommandGraphqlConfig,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandSource {
    #[serde(rename = "dataConnectorName")]
    pub data_connector_name: String,
    #[serde(rename = "dataConnectorCommand")]
    pub data_connector_command: DataConnectorCommand,
    #[serde(rename = "argumentMapping", default)]
    pub argument_mapping: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DataConnectorCommand {
    pub procedure: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandGraphqlConfig {
    #[serde(rename = "rootFieldName")]
    pub root_field_name: String,
    #[serde(rename = "rootFieldKind")]
    pub root_field_kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deprecated: Option<Value>,
}

// Permissions
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelPermissionsDefinition {
    #[serde(rename = "modelName")]
    pub model_name: String,
    pub permissions: Vec<ModelPermission>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelPermission {
    pub role: String,
    pub select: SelectPermission,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SelectPermission {
    pub filter: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandPermissionsDefinition {
    #[serde(rename = "commandName")]
    pub command_name: String,
    pub permissions: Vec<CommandPermission>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandPermission {
    pub role: String,
    #[serde(rename = "allowExecution")]
    pub allow_execution: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TypePermissionsDefinition {
    #[serde(rename = "typeName")]
    pub type_name: String,
    pub permissions: Vec<TypePermission>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TypePermission {
    pub role: String,
    pub output: OutputPermission,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutputPermission {
    #[serde(rename = "allowedFields")]
    pub allowed_fields: Vec<String>,
}

// Relationship
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RelationshipDefinition {
    pub name: String,
    pub source: String,
    pub target: RelationshipTarget,
    pub mapping: Vec<RelationshipMapping>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RelationshipTarget {
    pub model: RelationshipTargetModel,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RelationshipTargetModel {
    pub name: String,
    #[serde(rename = "relationshipType")]
    pub relationship_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RelationshipMapping {
    pub source: RelationshipField,
    pub target: RelationshipField,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RelationshipField {
    pub field: String,
}
