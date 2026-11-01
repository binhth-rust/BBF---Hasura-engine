use auth_types::Role;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use strum_macros::Display;

use lang_graphql::{
    ast::common::{self as ast, TypeContainer},
    mk_name,
    schema as gql_schema,
};
use metadata_resolve::{
    Qualified, QualifiedTypeName,
};
use open_dds::{
    aggregates::AggregateExpressionName,
    group_by::GroupByExpressionName,
    types::FieldName,
};

use crate::{
    Annotation, GDS, NamespaceAnnotation, aggregates::get_aggregate_select_output_type,
    mk_deprecation_status,
    types::{TypeId, output_type},
};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Display)]
pub enum GroupByOutputAnnotation {
    KeyField {
        field_name: FieldName,
    },
    AggregatesField {
        aggregate_expression: Qualified<AggregateExpressionName>,
    },
}

pub fn get_group_by_select_output_type(
    builder: &mut gql_schema::Builder<GDS>,
    group_by_expression: &metadata_resolve::GroupByExpression,
) -> Result<gql_schema::RegisteredTypeName, crate::Error> {
    Ok(builder.register_type(TypeId::GroupBySelectOutputType {
        group_by_expression_name: group_by_expression.name.clone(),
        graphql_type_name: group_by_expression
            .graphql
            .as_ref()
            .map(|graphql| &graphql.select_type_name)
            .ok_or_else(|| crate::Error::NoGraphQlSelectTypeNameForGroupByExpression {
                group_by_expression: group_by_expression.name.clone(),
            })?
            .clone(),
    }))
}

pub fn build_group_by_select_output_type(
    gds: &GDS,
    builder: &mut gql_schema::Builder<GDS>,
    group_by_expression_name: &Qualified<GroupByExpressionName>,
    graphql_type_name: &ast::TypeName,
) -> Result<gql_schema::TypeInfo<GDS>, crate::Error> {
    let group_by_expression = gds
        .metadata
        .group_by_expressions
        .get(group_by_expression_name)
        .ok_or_else(|| crate::Error::InternalGroupByExpressionNotFound {
            group_by_expression: group_by_expression_name.clone(),
        })?;

    let mut group_by_select_output_type_fields = BTreeMap::new();

    // Add "keys" field - object with all groupable fields
    add_keys_field(
        &mut group_by_select_output_type_fields,
        gds,
        builder,
        group_by_expression,
    )?;

    // Add "aggregates" field - aggregate expression output
    add_aggregates_field(
        &mut group_by_select_output_type_fields,
        gds,
        builder,
        group_by_expression,
    )?;

    Ok(gql_schema::TypeInfo::Object(gql_schema::Object::new(
        builder,
        graphql_type_name.clone(),
        group_by_expression.description.clone(),
        group_by_select_output_type_fields,
        BTreeMap::new(), // Interfaces
        vec![],          // Directives
    )))
}

fn add_keys_field(
    type_fields: &mut BTreeMap<ast::Name, gql_schema::Namespaced<GDS, gql_schema::Field<GDS>>>,
    gds: &GDS,
    builder: &mut gql_schema::Builder<GDS>,
    group_by_expression: &metadata_resolve::GroupByExpression,
) -> Result<(), crate::Error> {
    let keys_type_name = group_by_expression
        .graphql
        .as_ref()
        .ok_or_else(|| crate::Error::NoGraphQlConfigForGroupByExpression {
            group_by_expression: group_by_expression.name.clone(),
        })?
        .keys_type_name
        .clone();

    // Register and build the keys output type
    let keys_type = builder.register_type(TypeId::GroupByKeysOutputType {
        group_by_expression_name: group_by_expression.name.clone(),
        graphql_type_name: keys_type_name.clone(),
    });

    let field = gql_schema::Field::<GDS>::new(
        mk_name!("keys"),
        Some("The grouped keys".to_string()),
        Annotation::Output(super::OutputAnnotation::GroupBy(
            GroupByOutputAnnotation::KeyField {
                field_name: open_dds::types::FieldName::new(open_dds::identifier!("keys")),
            },
        )),
        TypeContainer::named_non_null(keys_type),
        BTreeMap::new(), // Arguments
        mk_deprecation_status(None),
    );

    let namespaced_field = builder.allow_all_namespaced(field);
    type_fields.insert(mk_name!("keys"), namespaced_field);

    Ok(())
}

fn add_aggregates_field(
    type_fields: &mut BTreeMap<ast::Name, gql_schema::Namespaced<GDS, gql_schema::Field<GDS>>>,
    gds: &GDS,
    builder: &mut gql_schema::Builder<GDS>,
    group_by_expression: &metadata_resolve::GroupByExpression,
) -> Result<(), crate::Error> {
    // Get the aggregate expression
    let aggregate_expression = gds
        .metadata
        .aggregate_expressions
        .get(&group_by_expression.operand.aggregate_expression)
        .ok_or_else(|| crate::Error::InternalAggregateExpressionNotFound {
            aggregate_expression: group_by_expression.operand.aggregate_expression.clone(),
        })?;

    let aggregate_output_type = get_aggregate_select_output_type(builder, aggregate_expression)?;

    let field = gql_schema::Field::<GDS>::new(
        mk_name!("aggregates"),
        Some("The aggregated values".to_string()),
        Annotation::Output(super::OutputAnnotation::GroupBy(
            GroupByOutputAnnotation::AggregatesField {
                aggregate_expression: group_by_expression.operand.aggregate_expression.clone(),
            },
        )),
        TypeContainer::named_non_null(aggregate_output_type),
        BTreeMap::new(), // Arguments
        mk_deprecation_status(None),
    );

    let namespaced_field = builder.allow_all_namespaced(field);
    type_fields.insert(mk_name!("aggregates"), namespaced_field);

    Ok(())
}

pub fn build_group_by_keys_output_type(
    gds: &GDS,
    builder: &mut gql_schema::Builder<GDS>,
    group_by_expression_name: &Qualified<GroupByExpressionName>,
    graphql_type_name: &ast::TypeName,
) -> Result<gql_schema::TypeInfo<GDS>, crate::Error> {
    let group_by_expression = gds
        .metadata
        .group_by_expressions
        .get(group_by_expression_name)
        .ok_or_else(|| crate::Error::InternalGroupByExpressionNotFound {
            group_by_expression: group_by_expression_name.clone(),
        })?;

    let mut keys_output_type_fields = BTreeMap::new();

    // Get the object type
    if let QualifiedTypeName::Custom(object_type_name) = &group_by_expression.operand.grouped_type
    {
        let object_type = gds
            .metadata
            .object_types
            .get(object_type_name)
            .ok_or_else(|| crate::Error::InternalTypeNotFound {
                type_name: object_type_name.clone(),
            })?;

        // Add each groupable field to the keys output type
        for groupable_field_info in &group_by_expression.operand.groupable_fields {
            let field_def = object_type
                .object_type
                .fields
                .get(&groupable_field_info.field_name)
                .ok_or_else(|| crate::Error::InternalObjectTypeFieldNotFound {
                    type_name: object_type_name.clone(),
                    field_name: groupable_field_info.field_name.clone(),
                })?;

            let field_graphql_name = ast::Name::new(groupable_field_info.field_name.as_str())
                .map_err(|e| crate::Error::InvalidGraphQlName { name: e.0 })?;

            let field_type = output_type::get_output_type(gds, builder, &field_def.field_type)?;

            let field = gql_schema::Field::<GDS>::new(
                field_graphql_name.clone(),
                groupable_field_info.description.clone(),
                Annotation::Output(super::OutputAnnotation::GroupBy(
                    GroupByOutputAnnotation::KeyField {
                        field_name: groupable_field_info.field_name.clone(),
                    },
                )),
                field_type,
                BTreeMap::new(),                                      // Arguments
                mk_deprecation_status(field_def.deprecated.as_ref()), // Use the field's deprecated status
            );

            // Check permissions for this field
            let allowed_roles = object_type
                .type_output_permissions
                .by_role
                .iter()
                .filter(|(_role, perms)| {
                    perms
                        .allowed_fields
                        .contains(&groupable_field_info.field_name)
                })
                .map(|(role, _perms)| (role.clone(), None))
                .collect::<HashMap<Role, Option<Box<NamespaceAnnotation>>>>();

            let namespaced_field = builder.conditional_namespaced(field, allowed_roles);

            if keys_output_type_fields
                .insert(field_graphql_name.clone(), namespaced_field)
                .is_some()
            {
                return Err(crate::Error::InternalDuplicateGroupableField {
                    group_by_expression: group_by_expression.name.clone(),
                    field_name: field_graphql_name,
                });
            }
        }
    }

    Ok(gql_schema::TypeInfo::Object(gql_schema::Object::new(
        builder,
        graphql_type_name.clone(),
        Some("Grouping keys".to_string()),
        keys_output_type_fields,
        BTreeMap::new(), // Interfaces
        vec![],          // Directives
    )))
}
