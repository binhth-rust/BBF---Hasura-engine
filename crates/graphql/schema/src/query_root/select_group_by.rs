//! Schema for 'select_group_by' operation
//!
//! A 'select_group_by' operation performs GROUP BY aggregations over the model's data

use std::collections::BTreeMap;

use lang_graphql::{ast::common as ast, schema as gql_schema};

use crate::group_by::get_group_by_select_output_type;
use crate::types::{self, Annotation};
use crate::{
    Error, GDS, RootFieldAnnotation, RootFieldKind, mk_deprecation_status, model_arguments,
    model_filter_input, permissions,
};
use metadata_resolve;

pub(crate) fn select_group_by_field(
    gds: &GDS,
    builder: &mut gql_schema::Builder<GDS>,
    model: &metadata_resolve::ModelWithPermissions,
    select_group_by: &metadata_resolve::SelectGroupByGraphQlDefinition,
    parent_type: &ast::TypeName,
) -> Result<
    (
        ast::Name,
        gql_schema::Namespaced<GDS, gql_schema::Field<GDS>>,
    ),
    Error,
> {
    let group_by_expression = gds
        .metadata
        .group_by_expressions
        .get(&select_group_by.group_by_expression_name)
        .ok_or_else(|| Error::InternalGroupByExpressionNotFound {
            group_by_expression: select_group_by.group_by_expression_name.clone(),
        })?;

    let root_field_name = select_group_by.query_root_field.clone();

    let arguments = generate_select_group_by_arguments(
        builder,
        model,
        group_by_expression,
        &select_group_by.query_root_field,
        parent_type,
    )?;

    let field_permissions = permissions::get_select_permissions_namespace_annotations(model);

    let output_typename = get_group_by_select_output_type(builder, group_by_expression)?;

    let field = builder.conditional_namespaced(
        gql_schema::Field::new(
            root_field_name.clone(),
            select_group_by.description.clone(),
            Annotation::Output(types::OutputAnnotation::RootField(
                RootFieldAnnotation::Model {
                    kind: RootFieldKind::SelectGroupBy,
                    name: model.model.name.clone(),
                },
            )),
            ast::TypeContainer::list_null(ast::TypeContainer::named_non_null(output_typename)),
            arguments,
            mk_deprecation_status(select_group_by.deprecated.as_ref()),
        ),
        field_permissions,
    );
    Ok((root_field_name, field))
}

pub fn generate_select_group_by_arguments(
    builder: &mut gql_schema::Builder<GDS>,
    model: &metadata_resolve::ModelWithPermissions,
    _group_by_expression: &metadata_resolve::GroupByExpression,
    parent_field_name: &ast::Name,
    parent_type: &ast::TypeName,
) -> Result<BTreeMap<ast::Name, gql_schema::Namespaced<GDS, gql_schema::InputField<GDS>>>, Error> {
    let mut arguments =
        BTreeMap::<ast::Name, gql_schema::Namespaced<GDS, gql_schema::InputField<GDS>>>::new();

    // Add model arguments (for parameterized models)
    model_arguments::add_model_arguments_field(
        &mut arguments,
        builder,
        model,
        parent_field_name,
        parent_type,
    )?;

    // Add filter argument (pre-aggregation WHERE clause) - reuse model's filter
    if let Some(filter_expression_type) = &model.filter_expression_type {
        if let Some(graphql_config) = &filter_expression_type.graphql {
            let filter_argument_name = lang_graphql::mk_name!("filter");
            model_filter_input::add_filter_input_argument_field(
                &mut arguments,
                &filter_argument_name,
                builder,
                model,
            )?;
        }
    }

    // Add limit argument
    let limit_argument_name = lang_graphql::mk_name!("limit");
    arguments.insert(
        limit_argument_name.clone(),
        builder.allow_all_namespaced(gql_schema::InputField::new(
            limit_argument_name,
            Some("Limit the number of dimension groups returned".to_string()),
            types::Annotation::Input(types::InputAnnotation::Model(
                types::ModelInputAnnotation::ModelLimitArgument,
            )),
            ast::TypeContainer::named_null(gql_schema::RegisteredTypeName::int()),
            None,
            gql_schema::DeprecationStatus::NotDeprecated,
        )),
    );

    // Add offset argument
    let offset_argument_name = lang_graphql::mk_name!("offset");
    arguments.insert(
        offset_argument_name.clone(),
        builder.allow_all_namespaced(gql_schema::InputField::new(
            offset_argument_name,
            Some("Skip the first N dimension groups".to_string()),
            types::Annotation::Input(types::InputAnnotation::Model(
                types::ModelInputAnnotation::ModelOffsetArgument,
            )),
            ast::TypeContainer::named_null(gql_schema::RegisteredTypeName::int()),
            None,
            gql_schema::DeprecationStatus::NotDeprecated,
        )),
    );

    // Add keys argument - which fields to group by (dimensions)
    let keys_argument_name = lang_graphql::mk_name!("keys");
    arguments.insert(
        keys_argument_name.clone(),
        builder.allow_all_namespaced(gql_schema::InputField::new(
            keys_argument_name,
            Some("Fields to group by".to_string()),
            types::Annotation::Input(types::InputAnnotation::GroupBy(
                types::GroupByInputAnnotation::GroupByKeysArgument,
            )),
            ast::TypeContainer::list_non_null(ast::TypeContainer::named_non_null(
                gql_schema::RegisteredTypeName::string(),
            )),
            None,
            gql_schema::DeprecationStatus::NotDeprecated,
        )),
    );

    // Add aggregates argument - which aggregations to compute
    let aggregates_argument_name = lang_graphql::mk_name!("aggregates");
    arguments.insert(
        aggregates_argument_name.clone(),
        builder.allow_all_namespaced(gql_schema::InputField::new(
            aggregates_argument_name,
            Some("Aggregations to compute".to_string()),
            types::Annotation::Input(types::InputAnnotation::GroupBy(
                types::GroupByInputAnnotation::GroupByAggregatesArgument,
            )),
            ast::TypeContainer::named_null(gql_schema::RegisteredTypeName::string()),
            None,
            gql_schema::DeprecationStatus::NotDeprecated,
        )),
    );

    Ok(arguments)
}
