//! model_source IR for 'select_group_by' operation
//!
//! A 'select_group_by' operation performs GROUP BY aggregations over rows of a model

use graphql_schema::{self, Annotation, BooleanExpressionAnnotation, GroupByInputAnnotation, InputAnnotation, ModelInputAnnotation, OutputAnnotation};
use graphql_schema::GDS;
use indexmap::IndexMap;
use lang_graphql::ast::common as ast;
use lang_graphql::normalized_ast;
use metadata_resolve;
use metadata_resolve::Qualified;
use open_dds;
use plan::count_model;
use plan_types::UsagesCounts;
use serde::Serialize;

use crate::arguments;
use crate::error;
use crate::filter;
use crate::flags::GraphqlIrFlags;

/// IR for the 'select_group_by' operation on a model
#[derive(Debug, Serialize)]
pub struct ModelSelectGroupBy<'n> {
    // The name of the field as published in the schema
    pub field_name: ast::Name,

    pub model_groups_selection: open_dds::query::ModelGroupsSelection,

    // The Graphql output type of the operation
    pub type_container: &'n ast::TypeContainer<ast::TypeName>,

    // All the models/commands used in this operation
    pub usage_counts: UsagesCounts,
}

/// Generates the IR for a 'select_group_by' operation
pub fn select_group_by_generate_ir<'n, 's>(
    field: &'n normalized_ast::Field<'s, GDS>,
    field_call: &'n normalized_ast::FieldCall<'s, GDS>,
    model_source: &'s metadata_resolve::ModelSource,
    model_name: &'s Qualified<open_dds::models::ModelName>,
    _group_by_expression_name: &'s Qualified<open_dds::group_by::GroupByExpressionName>,
    flags: &GraphqlIrFlags,
) -> Result<ModelSelectGroupBy<'n>, error::Error> {
    let mut usage_counts = UsagesCounts::new();

    let GroupByQuery {
        dimensions,
        mut aggregates,  // ← Make mutable to override
        dimension_limit,
        dimension_offset,
        where_clause,
        model_arguments,
        order_by,
    } = group_by_query(
        field_call,
        model_name,
        model_source,
        flags,
        &mut usage_counts,
    )?;

    // Parse aggregates from selection set (not from arguments)
    // Look for "aggregates" field in selection set
    for (_alias, selection_field) in &field.selection_set.fields {
        if let Ok(selection_field_call) = selection_field.field_call() {
            if let Annotation::Output(OutputAnnotation::GroupBy(
                graphql_schema::GroupByOutputAnnotation::AggregatesField { .. }
            )) = &selection_field_call.info.generic {
                // This is the "aggregates" field - parse its nested fields
                aggregates.clear(); // Clear argument-based aggregates
                for (agg_alias, _agg_field) in &selection_field.selection_set.fields {
                    // Each field in aggregates is an aggregate function
                    let aggregate_name = open_dds::query::Name::new(agg_alias.0.to_string().into());

                    // Create Count aggregate for _count field (COUNT(*))
                    let aggregate = open_dds::query::Aggregate {
                        function: open_dds::query::AggregationFunction::Count {},
                        operand: None, // None means COUNT(*), Some would be COUNT(column)
                    };

                    aggregates.insert(aggregate_name, aggregate);
                }
            }
        }
    }

    // Build the GROUP BY selection IR using ModelGroupsSelection
    let model_groups_selection = open_dds::query::ModelGroupsSelection {
        target: open_dds::query::ModelTarget {
            subgraph: model_name.subgraph.clone(),
            model_name: model_name.name.clone(),
            offset: None, // Main query offset - not used for dimensions
            order_by,
            arguments: model_arguments.unwrap_or_default(),
            filter: where_clause,
            limit: None, // Main query limit - not used for dimensions
        },
        selection: aggregates,
        dimensions: open_dds::query::ModelDimensions {
            dimensions,
            limit: dimension_limit,
            offset: dimension_offset,
        },
    };

    Ok(ModelSelectGroupBy {
        field_name: field_call.name.clone(),
        model_groups_selection,
        type_container: &field.type_container,
        usage_counts,
    })
}

pub struct GroupByQuery {
    pub dimensions: IndexMap<open_dds::query::Name, open_dds::query::Dimension>,
    pub aggregates: IndexMap<open_dds::query::Name, open_dds::query::Aggregate>,
    pub dimension_limit: Option<usize>,
    pub dimension_offset: Option<usize>,
    pub where_clause: Option<open_dds::query::BooleanExpression>,
    pub model_arguments: Option<IndexMap<open_dds::query::ArgumentName, open_dds::query::Value>>,
    pub order_by: Vec<open_dds::query::OrderByElement>,
}

pub fn group_by_query(
    field_call: &normalized_ast::FieldCall<'_, GDS>,
    model_name: &Qualified<open_dds::models::ModelName>,
    model_source: &metadata_resolve::ModelSource,
    flags: &GraphqlIrFlags,
    usage_counts: &mut UsagesCounts,
) -> Result<GroupByQuery, error::Error> {
    let mut dimensions = IndexMap::new();
    let mut aggregates = IndexMap::new();
    let mut dimension_limit = None;
    let mut dimension_offset = None;
    let mut where_input = None;
    let mut model_arguments_input = None;
    let mut order_by_input = None;

    // Add the name of the root model
    count_model(model_name, usage_counts);

    for field_call_argument in field_call.arguments.values() {
        match field_call_argument.info.generic {
            // Model arguments
            Annotation::Input(InputAnnotation::Model(
                ModelInputAnnotation::ModelArgumentsExpression,
            )) => {
                model_arguments_input = Some(field_call_argument.value.as_object()?);
            }

            // Keys argument - which fields to group by (dimensions)
            Annotation::Input(InputAnnotation::GroupBy(
                GroupByInputAnnotation::GroupByKeysArgument,
            )) => {
                // Parse keys array - each key is a field name to group by
                let keys_array = field_call_argument.value.as_list()?;
                for key_value in keys_array {
                    // Each key is a string representing a field name
                    let field_name_str = key_value.as_string()?;
                    let dimension_name = open_dds::query::Name::new(field_name_str.to_string().into());

                    // Create a Dimension for this field
                    let field_name_identifier = open_dds::identifier::Identifier::new(field_name_str.to_string())
                        .map_err(|_| error::Error::from(error::InternalEngineError::InternalGeneric {
                            description: format!("Invalid field name for dimension: {}", field_name_str),
                        }))?;

                    let dimension = open_dds::query::Dimension::Field {
                        column: open_dds::query::Operand::Field(
                            open_dds::query::ObjectFieldOperand {
                                target: Box::new(open_dds::query::ObjectFieldTarget {
                                    field_name: open_dds::types::FieldName::new(field_name_identifier),
                                    arguments: IndexMap::new(),
                                }),
                                nested: None,
                            },
                        ),
                        extraction: None,
                    };

                    dimensions.insert(dimension_name, dimension);
                }
            }

            // Filter input arguments - contains nested where/limit/offset/order_by
            Annotation::Input(InputAnnotation::Model(
                ModelInputAnnotation::ModelFilterInputArgument,
            )) => {
                let filter_input_object = field_call_argument.value.as_object()?;
                for filter_input_field_arg in filter_input_object.values() {
                    match filter_input_field_arg.info.generic {
                        // Where argument (the actual filter)
                        Annotation::Input(InputAnnotation::BooleanExpression(
                            BooleanExpressionAnnotation::BooleanExpressionRootField,
                        )) => {
                            if where_input.is_some() {
                                return Err(error::InternalEngineError::UnexpectedAnnotation {
                                    annotation: filter_input_field_arg.info.generic.clone(),
                                }
                                .into());
                            }
                            // where argument is optional
                            if !filter_input_field_arg
                                .value
                                .is_null(&flags.validate_non_null_graphql_variables)
                            {
                                where_input = Some(filter_input_field_arg.value.as_object()?);
                            }
                        }
                        // Ignore limit/offset/order_by in filter_input since they're handled as top-level args
                        Annotation::Input(InputAnnotation::Model(
                            ModelInputAnnotation::ModelLimitArgument
                            | ModelInputAnnotation::ModelOffsetArgument
                            | ModelInputAnnotation::ModelOrderByExpression,
                        )) => {
                            // Skip these - they should be passed as top-level arguments in GroupBy
                        }
                        _ => {
                            return Err(error::InternalEngineError::UnexpectedAnnotation {
                                annotation: filter_input_field_arg.info.generic.clone(),
                            }
                            .into());
                        }
                    }
                }
            }

            // Order by argument
            Annotation::Input(InputAnnotation::Model(
                ModelInputAnnotation::ModelOrderByExpression,
            )) => {
                if !field_call_argument
                    .value
                    .is_null(&flags.validate_non_null_graphql_variables)
                {
                    order_by_input = Some(&field_call_argument.value);
                }
            }

            // Limit argument (for dimensions)
            Annotation::Input(InputAnnotation::Model(
                ModelInputAnnotation::ModelLimitArgument,
            )) => {
                dimension_limit = field_call_argument
                    .value
                    .as_nullable(
                        &flags.validate_non_null_graphql_variables,
                        normalized_ast::Value::as_int_u32,
                    )
                    .map_err(error::Error::map_unexpected_value_to_external_error)?
                    .map(|l| l as usize);
            }

            // Offset argument (for dimensions)
            Annotation::Input(InputAnnotation::Model(
                ModelInputAnnotation::ModelOffsetArgument,
            )) => {
                dimension_offset = field_call_argument
                    .value
                    .as_nullable(
                        &flags.validate_non_null_graphql_variables,
                        normalized_ast::Value::as_int_u32,
                    )
                    .map_err(error::Error::map_unexpected_value_to_external_error)?
                    .map(|o| o as usize);
            }

            annotation => {
                return Err(error::InternalEngineError::UnexpectedAnnotation {
                    annotation: annotation.clone(),
                }
                .into());
            }
        }
    }

    let where_clause = match where_input {
        Some(where_input) => Some(filter::resolve_filter_expression_open_dd(
            where_input,
            flags,
            usage_counts,
        )?),
        None => None,
    };

    let model_arguments = model_arguments_input
        .map(|arguments_input| {
            arguments::resolve_model_arguments_input_opendd(
                arguments_input,
                &model_source.type_mappings,
                flags,
                usage_counts,
            )
        })
        .transpose()?;

    let order_by = match order_by_input {
        None => vec![],
        Some(order_by_value) => {
            crate::order_by::build_order_by_open_dd_ir(
                order_by_value,
                usage_counts,
                &model_source.data_connector,
            )?
        }
    };

    Ok(GroupByQuery {
        dimensions,
        aggregates,
        dimension_limit,
        dimension_offset,
        where_clause,
        model_arguments,
        order_by,
    })
}
