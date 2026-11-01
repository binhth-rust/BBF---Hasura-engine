use crate::{stages::graphql_config, types::error::ContextualError};
use error_context;
use open_dds::{
    aggregates::AggregateExpressionName,
    group_by::GroupByExpressionName,
    types::{CustomTypeName, FieldName},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use graphql_types::{self as ast};

use crate::{Qualified, QualifiedTypeName, QualifiedTypeReference};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupByExpressionsOutput {
    pub group_by_expressions: BTreeMap<Qualified<GroupByExpressionName>, GroupByExpression>,
    pub issues: Vec<GroupByExpressionIssue>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GroupByExpression {
    pub name: Qualified<GroupByExpressionName>,
    pub operand: GroupByOperand,
    pub graphql: Option<GroupByExpressionGraphqlConfig>,
    #[serde(default = "serde_ext::ser_default")]
    #[serde(skip_serializing_if = "serde_ext::is_ser_default")]
    pub description: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GroupByOperand {
    pub grouped_type: QualifiedTypeName,
    pub groupable_fields: Vec<GroupableFieldInfo>,
    pub aggregate_expression: Qualified<AggregateExpressionName>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GroupableFieldInfo {
    pub field_name: FieldName,
    #[serde(default = "serde_ext::ser_default")]
    #[serde(skip_serializing_if = "serde_ext::is_ser_default")]
    pub description: Option<String>,
    pub field_type: QualifiedTypeReference,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GroupByExpressionGraphqlConfig {
    pub select_type_name: ast::TypeName,
    pub keys_type_name: ast::TypeName,
    pub aggregates_input_type_name: ast::TypeName,
    pub having_input_type_name: ast::TypeName,
    pub order_by_type_name: ast::TypeName,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq, Clone)]
pub enum GroupByExpressionIssue {
    #[error(
        "the group by expression {name} defines a graphql section but it will not appear in the GraphQL API unless {config_name} is also configured in the GraphqlConfig"
    )]
    ConfigMissingFromGraphQlConfig {
        name: Qualified<GroupByExpressionName>,
        config_name: String,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum GroupByExpressionError {
    #[error("duplicate group by expression definition: {name}")]
    DuplicateGroupByExpressionDefinition {
        name: Qualified<GroupByExpressionName>,
    },

    #[error("the grouped type {type_name} for group by expression {name} has not been defined")]
    GroupedTypeNotFound {
        name: Qualified<GroupByExpressionName>,
        type_name: Qualified<CustomTypeName>,
    },

    #[error("the groupable field {field_name} in group by expression {name} is not defined in the grouped type {grouped_type}")]
    GroupableFieldNotFound {
        name: Qualified<GroupByExpressionName>,
        grouped_type: Qualified<CustomTypeName>,
        field_name: FieldName,
    },

    #[error("the groupable field {field_name} in group by expression {name} has arguments, which is not supported")]
    GroupableFieldHasArguments {
        name: Qualified<GroupByExpressionName>,
        grouped_type: Qualified<CustomTypeName>,
        field_name: FieldName,
    },

    #[error("duplicate groupable field {field_name} in group by expression {name}")]
    GroupableFieldDuplicated {
        name: Qualified<GroupByExpressionName>,
        field_name: FieldName,
    },

    #[error("the aggregate expression {aggregate_expression} referenced by group by expression {name} has not been defined")]
    AggregateExpressionNotFound {
        name: Qualified<GroupByExpressionName>,
        aggregate_expression: Qualified<AggregateExpressionName>,
    },

    #[error("the aggregate expression {aggregate_expression} referenced by group by expression {name} operates on type {aggregate_type}, but the group by expression operates on type {grouped_type}")]
    AggregateExpressionTypeMismatch {
        name: Qualified<GroupByExpressionName>,
        aggregate_expression: Qualified<AggregateExpressionName>,
        grouped_type: QualifiedTypeName,
        aggregate_type: QualifiedTypeName,
    },

    #[error("{aggregate_expression}'s GraphQL configuration {item} conflicts with the group by expression's {field_name} field")]
    AggregateExpressionGraphQLConflict {
        name: Qualified<GroupByExpressionName>,
        aggregate_expression: Qualified<AggregateExpressionName>,
        item: String,
        field_name: String,
    },

    #[error("error in GraphQL configuration: {graphql_config_error}")]
    GraphqlConfigError {
        group_by_expression_name: Qualified<GroupByExpressionName>,
        graphql_config_error: graphql_config::GraphqlConfigError,
    },
}

impl ContextualError for GroupByExpressionError {
    fn create_error_context(&self) -> Option<error_context::Context> {
        None // GroupByExpressionError doesn't have path information
    }
}
