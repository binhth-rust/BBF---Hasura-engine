use std::collections::BTreeMap;

use open_dds::group_by::GroupByExpressionName;
use open_dds::identifier::SubgraphName;
use open_dds::types::CustomTypeName;

use crate::helpers::check_for_duplicates;
use crate::stages::{aggregates, graphql_config, type_permissions};
use crate::types::subgraph::mk_qualified_type_reference;
use crate::{mk_name, Qualified, QualifiedTypeName};

mod types;
pub use types::*;

pub fn resolve(
    metadata_accessor: &open_dds::accessor::MetadataAccessor,
    object_types: &type_permissions::ObjectTypesWithPermissions,
    aggregate_expressions: &BTreeMap<
        Qualified<open_dds::aggregates::AggregateExpressionName>,
        aggregates::AggregateExpression,
    >,
    graphql_config: &graphql_config::GraphqlConfig,
    graphql_types: &mut graphql_config::GraphqlTypeNames,
) -> Result<GroupByExpressionsOutput, Vec<GroupByExpressionError>> {
    let mut resolved_group_by_expressions =
        BTreeMap::<Qualified<GroupByExpressionName>, GroupByExpression>::new();
    let mut issues = vec![];
    let mut results = vec![];

    for open_dds::accessor::QualifiedObject {
        path: _,
        subgraph,
        object: group_by_expression,
    } in &metadata_accessor.group_by_expressions
    {
        results.push(process_group_by_expression(
            object_types,
            aggregate_expressions,
            graphql_config,
            graphql_types,
            subgraph,
            group_by_expression,
            &mut resolved_group_by_expressions,
            &mut issues,
        ));
    }

    partition_eithers::collect_any_errors(results).map(|_| GroupByExpressionsOutput {
        group_by_expressions: resolved_group_by_expressions,
        issues,
    })
}

fn process_group_by_expression(
    object_types: &type_permissions::ObjectTypesWithPermissions,
    aggregate_expressions: &BTreeMap<
        Qualified<open_dds::aggregates::AggregateExpressionName>,
        aggregates::AggregateExpression,
    >,
    graphql_config: &graphql_config::GraphqlConfig,
    graphql_types: &mut graphql_config::GraphqlTypeNames,
    subgraph: &SubgraphName,
    group_by_expression: &open_dds::group_by::GroupByExpressionV1,
    resolved_group_by_expressions: &mut BTreeMap<
        Qualified<GroupByExpressionName>,
        GroupByExpression,
    >,
    issues: &mut Vec<GroupByExpressionIssue>,
) -> Result<(), GroupByExpressionError> {
    let group_by_expression_name = Qualified::new(subgraph.clone(), group_by_expression.name.clone());

    // Check for duplicates
    if resolved_group_by_expressions.contains_key(&group_by_expression_name) {
        return Err(GroupByExpressionError::DuplicateGroupByExpressionDefinition {
            name: group_by_expression_name,
        });
    }

    let resolved_group_by_expression = resolve_group_by_expression(
        object_types,
        aggregate_expressions,
        graphql_config,
        &group_by_expression_name,
        group_by_expression,
        graphql_types,
        issues,
    )?;

    resolved_group_by_expressions.insert(group_by_expression_name, resolved_group_by_expression);
    Ok(())
}

fn resolve_group_by_expression(
    object_types: &type_permissions::ObjectTypesWithPermissions,
    aggregate_expressions: &BTreeMap<
        Qualified<open_dds::aggregates::AggregateExpressionName>,
        aggregates::AggregateExpression,
    >,
    graphql_config: &graphql_config::GraphqlConfig,
    group_by_expression_name: &Qualified<GroupByExpressionName>,
    group_by_expression: &open_dds::group_by::GroupByExpressionV1,
    graphql_types: &mut graphql_config::GraphqlTypeNames,
    issues: &mut Vec<GroupByExpressionIssue>,
) -> Result<GroupByExpression, GroupByExpressionError> {
    let operand = match &group_by_expression.operand {
        open_dds::group_by::GroupByOperand::Object(object_operand) => {
            resolve_object_operand(
                object_types,
                aggregate_expressions,
                group_by_expression_name,
                object_operand,
            )?
        }
    };

    let graphql = resolve_group_by_expression_graphql_config(
        graphql_config,
        group_by_expression_name,
        group_by_expression.graphql.as_ref(),
        issues,
        graphql_types,
    )?;

    Ok(GroupByExpression {
        name: group_by_expression_name.clone(),
        operand,
        graphql,
        description: group_by_expression.description.clone(),
    })
}

fn resolve_object_operand(
    object_types: &type_permissions::ObjectTypesWithPermissions,
    aggregate_expressions: &BTreeMap<
        Qualified<open_dds::aggregates::AggregateExpressionName>,
        aggregates::AggregateExpression,
    >,
    group_by_expression_name: &Qualified<GroupByExpressionName>,
    object_operand: &open_dds::group_by::ObjectGroupByOperand,
) -> Result<GroupByOperand, GroupByExpressionError> {
    let grouped_type_name = qualify(&object_operand.grouped_type, &group_by_expression_name.subgraph);

    // Does the grouped object type exist?
    let grouped_object_type = object_types.get(&grouped_type_name).map_err(|_| {
        GroupByExpressionError::GroupedTypeNotFound {
            name: group_by_expression_name.clone(),
            type_name: grouped_type_name.clone(),
        }
    })?;

    // Check for duplicate groupable fields
    check_for_duplicates(&object_operand.groupable_fields, |field_def| {
        &field_def.field_name
    })
    .map_err(|field_def| GroupByExpressionError::GroupableFieldDuplicated {
        name: group_by_expression_name.clone(),
        field_name: field_def.field_name.clone(),
    })?;

    // Resolve groupable fields
    let groupable_fields = object_operand
        .groupable_fields
        .iter()
        .map(|field_def| {
            resolve_groupable_field(
                field_def,
                grouped_object_type,
                group_by_expression_name,
                &grouped_type_name,
            )
        })
        .collect::<Result<Vec<_>, GroupByExpressionError>>()?;

    // Resolve and validate the aggregate expression
    let aggregate_expression_name = qualify(
        &object_operand.aggregate_expression,
        &group_by_expression_name.subgraph,
    );

    let aggregate_expression = aggregate_expressions
        .get(&aggregate_expression_name)
        .ok_or_else(|| GroupByExpressionError::AggregateExpressionNotFound {
            name: group_by_expression_name.clone(),
            aggregate_expression: aggregate_expression_name.clone(),
        })?;

    // Check that the aggregate expression operates on the same type as the group by expression
    let grouped_type_qualified = QualifiedTypeName::Custom(grouped_type_name.clone());
    if aggregate_expression.operand.aggregated_type != grouped_type_qualified {
        return Err(GroupByExpressionError::AggregateExpressionTypeMismatch {
            name: group_by_expression_name.clone(),
            aggregate_expression: aggregate_expression_name.clone(),
            grouped_type: grouped_type_qualified,
            aggregate_type: aggregate_expression.operand.aggregated_type.clone(),
        });
    }

    Ok(GroupByOperand {
        grouped_type: grouped_type_qualified,
        groupable_fields,
        aggregate_expression: aggregate_expression_name,
    })
}

fn resolve_groupable_field(
    field_def: &open_dds::group_by::GroupableFieldDefinition,
    grouped_object_type: &type_permissions::ObjectTypeWithPermissions,
    group_by_expression_name: &Qualified<GroupByExpressionName>,
    grouped_type_name: &Qualified<CustomTypeName>,
) -> Result<GroupableFieldInfo, GroupByExpressionError> {
    // Does the field exist in the grouped object type?
    let object_field_def = grouped_object_type
        .object_type
        .fields
        .get(&field_def.field_name)
        .ok_or_else(|| GroupByExpressionError::GroupableFieldNotFound {
            name: group_by_expression_name.clone(),
            grouped_type: grouped_type_name.clone(),
            field_name: field_def.field_name.clone(),
        })?;

    // Fields with arguments cannot be grouped by
    if !object_field_def.field_arguments.is_empty() {
        return Err(GroupByExpressionError::GroupableFieldHasArguments {
            name: group_by_expression_name.clone(),
            grouped_type: grouped_type_name.clone(),
            field_name: field_def.field_name.clone(),
        });
    }

    // Convert the field type to a qualified type reference
    let field_type = mk_qualified_type_reference(
        &field_def.field_type,
        &group_by_expression_name.subgraph,
    );

    Ok(GroupableFieldInfo {
        field_name: field_def.field_name.clone(),
        description: field_def.description.clone(),
        field_type,
    })
}

fn resolve_group_by_expression_graphql_config(
    graphql_config: &graphql_config::GraphqlConfig,
    group_by_expression_name: &Qualified<GroupByExpressionName>,
    group_by_expression_graphql_definition: Option<
        &open_dds::group_by::GroupByExpressionGraphQlDefinition,
    >,
    issues: &mut Vec<GroupByExpressionIssue>,
    graphql_types: &mut graphql_config::GraphqlTypeNames,
) -> Result<Option<GroupByExpressionGraphqlConfig>, GroupByExpressionError> {
    let graphql_def = match group_by_expression_graphql_definition {
        None => return Ok(None),
        Some(def) => def,
    };

    // Validate and store GraphQL type names
    let select_type_name = mk_name(graphql_def.select_type_name.as_ref())
        .map(graphql_types::TypeName)
        .map_err(|graphql_config_error| GroupByExpressionError::GraphqlConfigError {
            group_by_expression_name: group_by_expression_name.clone(),
            graphql_config_error,
        })?;

    let keys_type_name = mk_name(graphql_def.keys_type_name.as_ref())
        .map(graphql_types::TypeName)
        .map_err(|graphql_config_error| GroupByExpressionError::GraphqlConfigError {
            group_by_expression_name: group_by_expression_name.clone(),
            graphql_config_error,
        })?;

    let aggregates_input_type_name = mk_name(graphql_def.aggregates_input_type_name.as_ref())
        .map(graphql_types::TypeName)
        .map_err(|graphql_config_error| GroupByExpressionError::GraphqlConfigError {
            group_by_expression_name: group_by_expression_name.clone(),
            graphql_config_error,
        })?;

    let having_input_type_name = mk_name(graphql_def.having_input_type_name.as_ref())
        .map(graphql_types::TypeName)
        .map_err(|graphql_config_error| GroupByExpressionError::GraphqlConfigError {
            group_by_expression_name: group_by_expression_name.clone(),
            graphql_config_error,
        })?;

    let order_by_type_name = mk_name(graphql_def.order_by_type_name.as_ref())
        .map(graphql_types::TypeName)
        .map_err(|graphql_config_error| GroupByExpressionError::GraphqlConfigError {
            group_by_expression_name: group_by_expression_name.clone(),
            graphql_config_error,
        })?;

    // Store all type names in the global registry
    graphql_types
        .store(Some(&select_type_name))
        .map_err(|graphql_config_error| GroupByExpressionError::GraphqlConfigError {
            group_by_expression_name: group_by_expression_name.clone(),
            graphql_config_error,
        })?;

    graphql_types
        .store(Some(&keys_type_name))
        .map_err(|graphql_config_error| GroupByExpressionError::GraphqlConfigError {
            group_by_expression_name: group_by_expression_name.clone(),
            graphql_config_error,
        })?;

    graphql_types
        .store(Some(&aggregates_input_type_name))
        .map_err(|graphql_config_error| GroupByExpressionError::GraphqlConfigError {
            group_by_expression_name: group_by_expression_name.clone(),
            graphql_config_error,
        })?;

    graphql_types
        .store(Some(&having_input_type_name))
        .map_err(|graphql_config_error| GroupByExpressionError::GraphqlConfigError {
            group_by_expression_name: group_by_expression_name.clone(),
            graphql_config_error,
        })?;

    graphql_types
        .store(Some(&order_by_type_name))
        .map_err(|graphql_config_error| GroupByExpressionError::GraphqlConfigError {
            group_by_expression_name: group_by_expression_name.clone(),
            graphql_config_error,
        })?;

    // Check if global group by config is missing
    if graphql_config.query.group_by_config.is_none() {
        issues.push(GroupByExpressionIssue::ConfigMissingFromGraphQlConfig {
            name: group_by_expression_name.clone(),
            config_name: "query.groupBy".to_string(),
        });
        return Ok(None);
    }

    Ok(Some(GroupByExpressionGraphqlConfig {
        select_type_name,
        keys_type_name,
        aggregates_input_type_name,
        having_input_type_name,
        order_by_type_name,
    }))
}

fn qualify<T: std::fmt::Display + std::clone::Clone>(
    item: &T,
    subgraph: &SubgraphName,
) -> Qualified<T> {
    Qualified::new(subgraph.clone(), item.clone())
}
