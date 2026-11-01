use serde::{Deserialize, Serialize};

use crate::{
    aggregates::AggregateExpressionName,
    identifier::Identifier,
    str_newtype,
    types::{CustomTypeName, Deprecated, FieldName, GraphQlTypeName, TypeReference},
};

str_newtype!(GroupByExpressionName over Identifier | doc "The name of a group by expression.");

/// Definition of a group by expression on an OpenDD type.
#[derive(Serialize, Clone, Debug, PartialEq, opendds_derive::OpenDd)]
#[serde(tag = "version", content = "definition")]
#[serde(rename_all = "camelCase")]
#[opendd(
    as_versioned_with_definition,
    json_schema(
        title = "GroupByExpression",
        example = "GroupByExpression::example"
    )
)]
pub enum GroupByExpression {
    V1(GroupByExpressionV1),
}

impl GroupByExpression {
    fn example() -> serde_json::Value {
        serde_json::json!({
            "kind": "GroupByExpression",
            "version": "v1",
            "definition": {
                "name": "Invoice_group_by_exp",
                "operand": {
                    "object": {
                        "groupedType": "Invoice",
                        "groupableFields": [
                            {
                                "fieldName": "CustomerId",
                                "fieldType": "Int4!"
                            },
                            {
                                "fieldName": "BillingCountry",
                                "fieldType": "Varchar"
                            }
                        ],
                        "aggregateExpression": "Invoice_aggregate_exp"
                    }
                },
                "graphql": {
                    "selectTypeName": "Invoice_group_by_result",
                    "keysTypeName": "Invoice_group_by_keys",
                    "aggregatesInputTypeName": "Invoice_group_by_aggregates_input",
                    "havingInputTypeName": "Invoice_group_by_having_input",
                    "orderByTypeName": "Invoice_group_by_order_by"
                },
                "description": "Group and aggregate over Invoices",
            }
        })
    }

    pub fn upgrade(self) -> GroupByExpressionV1 {
        match self {
            GroupByExpression::V1(v1) => v1,
        }
    }
}

#[derive(Serialize, Clone, Debug, PartialEq, opendds_derive::OpenDd)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[opendd(json_schema(title = "GroupByExpressionV1"))]
/// Definition of how to group by and aggregate over a particular operand type
pub struct GroupByExpressionV1 {
    /// The name of the group by expression.
    pub name: GroupByExpressionName,
    /// The type this group by expression operates over, and its associated configuration
    pub operand: GroupByOperand,
    /// Configuration for how this group by should appear in the GraphQL schema.
    pub graphql: Option<GroupByExpressionGraphQlDefinition>,
    /// The description of the group by expression.
    /// Gets added to the description of the command's root field in the GraphQL schema.
    pub description: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, opendds_derive::OpenDd)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
/// Definition of a group by expression's operand
#[opendd(externally_tagged, json_schema(title = "GroupByOperand"))]
pub enum GroupByOperand {
    /// If the operand is an object type
    #[opendd(json_schema(title = "Object"))]
    Object(ObjectGroupByOperand),
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash, opendds_derive::OpenDd)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[opendd(json_schema(title = "ObjectGroupByOperand"))]
/// Definition of a group by over an object-typed operand
pub struct ObjectGroupByOperand {
    /// The name of the object type the group by expression is operating on
    pub grouped_type: CustomTypeName,
    /// The fields on the object that can be used for grouping
    pub groupable_fields: Vec<GroupableFieldDefinition>,
    /// The aggregate expression used for aggregations within groups
    pub aggregate_expression: AggregateExpressionName,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash, opendds_derive::OpenDd)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[opendd(json_schema(title = "GroupableFieldDefinition"))]
/// Definition of a groupable field on an object type
pub struct GroupableFieldDefinition {
    /// The name of the field on the operand grouped type that can be grouped by
    pub field_name: FieldName,
    /// A description of the groupable field.
    /// Gets added to the description of the field in the GraphQL schema.
    pub description: Option<String>,
    /// The type of the field (e.g., "Int4!", "Varchar")
    pub field_type: TypeReference,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq, opendds_derive::OpenDd)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[opendd(json_schema(
    title = "GroupByExpressionGraphQlDefinition",
    example = "GroupByExpressionGraphQlDefinition::example"
))]
/// The definition of how a group by expression should appear in the GraphQL API.
pub struct GroupByExpressionGraphQlDefinition {
    /// The type name to use for the group by result type
    pub select_type_name: GraphQlTypeName,
    /// The type name to use for the group keys type
    pub keys_type_name: GraphQlTypeName,
    /// The type name to use for the aggregates input type
    pub aggregates_input_type_name: GraphQlTypeName,
    /// The type name to use for the having input type
    pub having_input_type_name: GraphQlTypeName,
    /// The type name to use for the order by type
    pub order_by_type_name: GraphQlTypeName,
    /// Whether this command root field is deprecated.
    /// If set, this will be added to the graphql schema as a deprecated field.
    pub deprecated: Option<Deprecated>,
}

impl GroupByExpressionGraphQlDefinition {
    fn example() -> serde_json::Value {
        serde_json::json!({
            "selectTypeName": "Invoice_group_by_result",
            "keysTypeName": "Invoice_group_by_keys",
            "aggregatesInputTypeName": "Invoice_group_by_aggregates_input",
            "havingInputTypeName": "Invoice_group_by_having_input",
            "orderByTypeName": "Invoice_group_by_order_by"
        })
    }
}
