use anyhow::{Context, Result};
use convert_case::{Case, Casing};
use indexmap::IndexMap;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

use crate::ndc_types::{self, Schema};
use crate::opendd_types::*;

pub struct OpenDDGenerator {
    connector_name: String,
    connector_url: String,
    subgraph_name: String,
    enable_permissions: bool,
    admin_role: String,
    enable_subscriptions: bool,
    polling_interval_ms: u64,
}

impl OpenDDGenerator {
    pub fn new(
        connector_name: String,
        connector_url: String,
        subgraph_name: String,
        enable_permissions: bool,
        admin_role: String,
        enable_subscriptions: bool,
        polling_interval_ms: u64,
    ) -> Self {
        Self {
            connector_name,
            connector_url,
            subgraph_name,
            enable_permissions,
            admin_role,
            enable_subscriptions,
            polling_interval_ms,
        }
    }

    pub fn generate(&self, schema: Schema) -> Result<OpenDD> {
        let mut objects = Vec::new();

        // 1. Generate DataConnectorLink with full schema
        objects.push(self.generate_data_connector_link(&schema)?);

        // 2. Generate ScalarTypes and their representations
        for (scalar_name, _) in &schema.scalar_types {
            objects.push(self.generate_scalar_type(scalar_name));
            objects.push(self.generate_scalar_representation(scalar_name));
        }

        // 3. Generate ObjectTypes from NDC object_types
        for (object_name, object_type) in &schema.object_types {
            objects.push(self.generate_object_type(object_name, object_type)?);
        }

        // 4. Generate Models from collections
        let mut generated_types = HashSet::new();
        for collection in &schema.collections {
            // Generate supporting types for the model
            let supporting = self.generate_model_supporting_types(
                &collection.name,
                &collection.collection_type,
                &mut generated_types,
            )?;
            objects.extend(supporting);

            // Generate the model itself
            objects.push(self.generate_model(collection)?);

            // Generate permissions if enabled
            if self.enable_permissions {
                objects.push(self.generate_model_permissions(&collection.name));
                objects.push(self.generate_type_permissions(&collection.collection_type));
            }
        }

        // 5. Generate Commands from functions and procedures
        for function in &schema.functions {
            objects.push(self.generate_command(
                &function.name,
                &function.description,
                &function.arguments,
                &function.result_type,
                "Query",
                false,
            )?);

            if self.enable_permissions {
                objects.push(self.generate_command_permissions(&function.name));
            }
        }

        for procedure in &schema.procedures {
            objects.push(self.generate_command(
                &procedure.name,
                &procedure.description,
                &procedure.arguments,
                &procedure.result_type,
                "Mutation",
                true,
            )?);

            if self.enable_permissions {
                objects.push(self.generate_command_permissions(&procedure.name));
            }
        }

        // 6. Generate Relationships from foreign keys
        for collection in &schema.collections {
            for (fk_name, fk) in &collection.foreign_keys {
                objects.push(self.generate_relationship(
                    fk_name,
                    &collection.name,
                    &fk.foreign_collection,
                    &fk.column_mapping,
                )?);
            }
        }

        // Create subgraphs
        let subgraphs = vec![
            Subgraph {
                name: "globals".to_string(),
                objects: vec![self.generate_graphql_config()],
            },
            Subgraph {
                name: self.subgraph_name.clone(),
                objects,
            },
        ];

        Ok(OpenDD {
            version: "v3".to_string(),
            flags: HashMap::new(),
            subgraphs,
        })
    }

    fn generate_graphql_config(&self) -> Object {
        Object::GraphqlConfig {
            version: "v1".to_string(),
            definition: GraphqlConfigDefinition {
                query: GraphqlQueryConfig {
                    root_operation_type_name: "Query".to_string(),
                    arguments_input: FieldNameConfig {
                        field_name: "args".to_string(),
                    },
                    limit_input: FieldNameConfig {
                        field_name: "limit".to_string(),
                    },
                    offset_input: FieldNameConfig {
                        field_name: "offset".to_string(),
                    },
                    filter_input: FilterInputConfig {
                        field_name: "where".to_string(),
                        operator_names: OperatorNames {
                            and: "_and".to_string(),
                            or: "_or".to_string(),
                            not: "_not".to_string(),
                        },
                    },
                    order_by_input: OrderByInputConfig {
                        field_name: "orderBy".to_string(),
                        enum_direction_values: EnumDirectionValues {
                            asc: "Asc".to_string(),
                            desc: "Desc".to_string(),
                        },
                        enum_type_names: vec![EnumTypeName {
                            directions: vec!["Asc".to_string(), "Desc".to_string()],
                            type_name: "OrderBy".to_string(),
                        }],
                    },
                },
                mutation: GraphqlMutationConfig {
                    root_operation_type_name: "Mutation".to_string(),
                },
                subscription: None,
                apollo_federation: None,
            },
        }
    }

    fn generate_data_connector_link(&self, schema: &Schema) -> Result<Object> {
        let schema_json = json!({
            "scalar_types": schema.scalar_types,
            "object_types": schema.object_types,
            "collections": schema.collections,
            "functions": schema.functions,
            "procedures": schema.procedures,
        });

        Ok(Object::DataConnectorLink {
            version: "v1".to_string(),
            definition: DataConnectorLinkDefinition {
                name: self.connector_name.clone(),
                url: UrlConfig {
                    read_write_urls: ReadWriteUrls {
                        read: UrlValue {
                            value: self.connector_url.clone(),
                        },
                        write: UrlValue {
                            value: self.connector_url.clone(),
                        },
                    },
                },
                headers: HashMap::new(),
                schema: DataConnectorSchema {
                    version: "v0.2".to_string(),
                    schema: schema_json,
                },
            },
        })
    }

    fn generate_scalar_type(&self, scalar_name: &str) -> Object {
        let graphql_name = self.to_graphql_type_name(scalar_name);

        Object::ScalarType {
            version: "v1".to_string(),
            definition: ScalarTypeDefinition {
                name: scalar_name.to_string(),
                graphql: GraphqlTypeName {
                    type_name: graphql_name,
                },
                description: None,
            },
        }
    }

    fn generate_scalar_representation(&self, scalar_name: &str) -> Object {
        let comparison_type_name = format!("{}BoolExp", self.to_graphql_type_name(scalar_name));

        Object::DataConnectorScalarRepresentation {
            version: "v1".to_string(),
            definition: DataConnectorScalarRepresentationDefinition {
                data_connector_name: self.connector_name.clone(),
                data_connector_scalar_type: scalar_name.to_string(),
                representation: scalar_name.to_string(),
                graphql: Some(GraphqlScalarConfig {
                    comparison_expression_type_name: comparison_type_name,
                }),
            },
        }
    }

    fn generate_object_type(
        &self,
        object_name: &str,
        object_type: &ndc_types::ObjectType,
    ) -> Result<Object> {
        let mut fields = Vec::new();
        let mut field_mapping = HashMap::new();

        for (field_name, field) in &object_type.fields {
            let opendd_field_name = self.to_pascal_case(field_name);
            let field_type_str = self.ndc_type_to_opendd_type(&field.field_type);

            fields.push(ObjectField {
                name: opendd_field_name.clone(),
                field_type: field_type_str,
                description: field.description.clone(),
                deprecated: None,
                arguments: vec![],
            });

            field_mapping.insert(
                opendd_field_name,
                FieldMapping {
                    column: ColumnMapping {
                        name: field_name.clone(),
                        argument_mapping: None,
                    },
                },
            );
        }

        let graphql_type_name = self.to_graphql_type_name(object_name);

        Ok(Object::ObjectType {
            version: "v1".to_string(),
            definition: ObjectTypeDefinition {
                name: object_name.to_string(),
                fields,
                global_id_fields: None,
                graphql: ObjectTypeGraphqlConfig {
                    type_name: graphql_type_name.clone(),
                    input_type_name: format!("{}Input", graphql_type_name),
                    apollo_federation: None,
                },
                description: object_type.description.clone(),
                data_connector_type_mapping: vec![DataConnectorTypeMapping {
                    data_connector_name: self.connector_name.clone(),
                    data_connector_object_type: object_name.to_string(),
                    field_mapping,
                }],
            },
        })
    }

    fn generate_model(&self, collection: &ndc_types::CollectionInfo) -> Result<Object> {
        let model_name = self.to_pascal_case(&collection.name);
        let object_type = collection.collection_type.clone();

        let mut arguments = Vec::new();
        let mut argument_mapping = HashMap::new();

        for (arg_name, arg_info) in &collection.arguments {
            let opendd_arg_name = self.to_camel_case(arg_name);
            let arg_type = self.ndc_type_to_opendd_type(&arg_info.argument_type);

            arguments.push(ModelArgument {
                name: opendd_arg_name.clone(),
                argument_type: arg_type,
                description: arg_info.description.clone(),
            });

            argument_mapping.insert(opendd_arg_name, arg_name.clone());
        }

        let filter_type = format!("{}BoolExp", model_name);
        let order_by_type = format!("{}OrderByExp", model_name);
        let aggregate_type = format!("{}AggExp", model_name);
        let arguments_input_type = format!("{}Arguments", model_name);
        let filter_input_type = format!("{}FilterInput", model_name);

        let query_root_field = self.to_camel_case(&collection.name);
        let aggregate_root_field = format!("{}Aggregate", query_root_field);

        Ok(Object::Model {
            version: "v2".to_string(),
            definition: ModelDefinition {
                name: model_name.clone(),
                object_type,
                global_id_source: false,
                arguments,
                source: ModelSource {
                    data_connector_name: self.connector_name.clone(),
                    collection: collection.name.clone(),
                    argument_mapping,
                },
                filter_expression_type: filter_type,
                order_by_expression: order_by_type.clone(),
                aggregate_expression: aggregate_type.clone(),
                unique_identifiers: None,
                graphql: ModelGraphqlConfig {
                    select_uniques: vec![],
                    select_many: SelectManyConfig {
                        query_root_field: query_root_field.clone(),
                        description: collection.description.clone(),
                        deprecated: None,
                        subscription: SubscriptionConfig {
                            root_field: query_root_field.clone(),
                            description: None,
                            deprecated: None,
                            polling_interval_ms: self.polling_interval_ms,
                        },
                    },
                    arguments_input_type,
                    apollo_federation: None,
                    filter_input_type_name: filter_input_type,
                    aggregate: AggregateConfig {
                        query_root_field: aggregate_root_field.clone(),
                        description: None,
                        deprecated: None,
                        subscription: SubscriptionConfig {
                            root_field: aggregate_root_field,
                            description: None,
                            deprecated: None,
                            polling_interval_ms: self.polling_interval_ms,
                        },
                    },
                },
                description: collection.description.clone(),
            },
        })
    }

    fn generate_model_supporting_types(
        &self,
        collection_name: &str,
        object_type_name: &str,
        generated: &mut HashSet<String>,
    ) -> Result<Vec<Object>> {
        let mut objects = Vec::new();
        let model_name = self.to_pascal_case(collection_name);

        // Generate BooleanExpressionType
        let bool_exp_name = format!("{}BoolExp", model_name);
        if !generated.contains(&bool_exp_name) {
            objects.push(self.generate_boolean_expression(object_type_name, &bool_exp_name)?);
            generated.insert(bool_exp_name);
        }

        // Generate OrderByExpression
        let order_by_name = format!("{}OrderByExp", model_name);
        if !generated.contains(&order_by_name) {
            objects.push(self.generate_order_by_expression(object_type_name, &order_by_name)?);
            generated.insert(order_by_name);
        }

        // Generate AggregateExpression
        let agg_exp_name = format!("{}AggExp", model_name);
        if !generated.contains(&agg_exp_name) {
            objects.push(self.generate_aggregate_expression(object_type_name, &agg_exp_name)?);
            generated.insert(agg_exp_name);
        }

        Ok(objects)
    }

    fn generate_boolean_expression(
        &self,
        object_type: &str,
        bool_exp_name: &str,
    ) -> Result<Object> {
        // For simplicity, we're creating a minimal boolean expression
        // In a production system, you'd inspect the object type's fields
        Ok(Object::BooleanExpressionType {
            version: "v1".to_string(),
            definition: BooleanExpressionTypeDefinition {
                name: bool_exp_name.to_string(),
                operand: BooleanExpressionOperand {
                    object: BooleanExpressionObject {
                        object_type: object_type.to_string(),
                        comparable_fields: vec![], // Would be populated from object fields
                        comparable_relationships: vec![],
                    },
                },
                logical_operators: LogicalOperators { enable: true },
                is_null: IsNullConfig { enable: true },
                graphql: BooleanExpressionGraphqlConfig {
                    type_name: bool_exp_name.to_string(),
                },
            },
        })
    }

    fn generate_order_by_expression(
        &self,
        object_type: &str,
        order_by_name: &str,
    ) -> Result<Object> {
        Ok(Object::OrderByExpression {
            version: "v1".to_string(),
            definition: OrderByExpressionDefinition {
                name: order_by_name.to_string(),
                operand: OrderByExpressionOperand {
                    object: OrderByExpressionObject {
                        ordered_type: object_type.to_string(),
                        orderable_fields: vec![], // Would be populated from object fields
                        orderable_relationships: vec![],
                    },
                },
                graphql: OrderByExpressionGraphqlConfig {
                    expression_type_name: order_by_name.to_string(),
                },
                description: None,
            },
        })
    }

    fn generate_aggregate_expression(
        &self,
        object_type: &str,
        agg_exp_name: &str,
    ) -> Result<Object> {
        Ok(Object::AggregateExpression {
            version: "v1".to_string(),
            definition: AggregateExpressionDefinition {
                name: agg_exp_name.to_string(),
                operand: AggregateExpressionOperand {
                    object: AggregateExpressionObject {
                        aggregated_type: object_type.to_string(),
                        aggregatable_fields: vec![], // Would be populated from object fields
                    },
                },
                count: CountConfig {
                    enable: true,
                    description: None,
                    return_type: "Int64".to_string(),
                },
                count_distinct: None,
                graphql: AggregateExpressionGraphqlConfig {
                    select_type_name: agg_exp_name.to_string(),
                    deprecated: None,
                },
                description: None,
            },
        })
    }

    fn generate_command(
        &self,
        name: &str,
        description: &Option<String>,
        arguments: &HashMap<String, ndc_types::ArgumentInfo>,
        result_type: &ndc_types::Type,
        root_field_kind: &str,
        is_procedure: bool,
    ) -> Result<Object> {
        let command_name = self.to_pascal_case(name);
        let root_field_name = self.to_camel_case(name);

        let mut cmd_arguments = Vec::new();
        let mut argument_mapping = HashMap::new();

        for (arg_name, arg_info) in arguments {
            let opendd_arg_name = self.to_camel_case(arg_name);
            let arg_type = self.ndc_type_to_opendd_type(&arg_info.argument_type);

            cmd_arguments.push(ModelArgument {
                name: opendd_arg_name.clone(),
                argument_type: arg_type,
                description: arg_info.description.clone(),
            });

            argument_mapping.insert(opendd_arg_name, arg_name.clone());
        }

        let output_type = self.ndc_type_to_opendd_type(result_type);

        Ok(Object::Command {
            version: "v1".to_string(),
            definition: CommandDefinition {
                name: command_name,
                output_type,
                arguments: cmd_arguments,
                source: CommandSource {
                    data_connector_name: self.connector_name.clone(),
                    data_connector_command: DataConnectorCommand {
                        procedure: name.to_string(),
                    },
                    argument_mapping,
                },
                graphql: CommandGraphqlConfig {
                    root_field_name,
                    root_field_kind: root_field_kind.to_string(),
                    deprecated: None,
                },
                description: description.clone(),
            },
        })
    }

    fn generate_relationship(
        &self,
        name: &str,
        source_collection: &str,
        target_collection: &str,
        column_mapping: &HashMap<String, String>,
    ) -> Result<Object> {
        let relationship_name = self.to_camel_case(name);
        let source_type = self.to_pascal_case(source_collection);
        let target_model = self.to_pascal_case(target_collection);

        let mut mappings = Vec::new();
        for (source_field, target_field) in column_mapping {
            mappings.push(RelationshipMapping {
                source: RelationshipField {
                    field: self.to_pascal_case(source_field),
                },
                target: RelationshipField {
                    field: self.to_pascal_case(target_field),
                },
            });
        }

        Ok(Object::Relationship {
            version: "v1".to_string(),
            definition: RelationshipDefinition {
                name: relationship_name,
                source: source_type,
                target: RelationshipTarget {
                    model: RelationshipTargetModel {
                        name: target_model,
                        relationship_type: "Object".to_string(),
                    },
                },
                mapping: mappings,
                description: None,
            },
        })
    }

    fn generate_model_permissions(&self, model_name: &str) -> Object {
        let model = self.to_pascal_case(model_name);

        Object::ModelPermissions {
            version: "v1".to_string(),
            definition: ModelPermissionsDefinition {
                model_name: model,
                permissions: vec![ModelPermission {
                    role: self.admin_role.clone(),
                    select: SelectPermission {
                        filter: json!(null),
                    },
                }],
            },
        }
    }

    fn generate_command_permissions(&self, command_name: &str) -> Object {
        let command = self.to_pascal_case(command_name);

        Object::CommandPermissions {
            version: "v1".to_string(),
            definition: CommandPermissionsDefinition {
                command_name: command,
                permissions: vec![CommandPermission {
                    role: self.admin_role.clone(),
                    allow_execution: true,
                }],
            },
        }
    }

    fn generate_type_permissions(&self, type_name: &str) -> Object {
        Object::TypePermissions {
            version: "v1".to_string(),
            definition: TypePermissionsDefinition {
                type_name: type_name.to_string(),
                permissions: vec![TypePermission {
                    role: self.admin_role.clone(),
                    output: OutputPermission {
                        allowed_fields: vec![], // Would list all fields
                    },
                }],
            },
        }
    }

    // Helper methods for type conversion and naming
    fn ndc_type_to_opendd_type(&self, ndc_type: &ndc_types::Type) -> String {
        match ndc_type {
            ndc_types::Type::Named { name } => name.clone(),
            ndc_types::Type::Nullable { underlying_type } => {
                self.ndc_type_to_opendd_type(underlying_type)
            }
            ndc_types::Type::Array { element_type } => {
                format!("[{}]", self.ndc_type_to_opendd_type(element_type))
            }
            ndc_types::Type::Predicate { object_type_name } => {
                format!("{}BoolExp", self.to_graphql_type_name(object_type_name))
            }
        }
    }

    fn to_pascal_case(&self, s: &str) -> String {
        s.to_case(Case::Pascal)
    }

    fn to_camel_case(&self, s: &str) -> String {
        s.to_case(Case::Camel)
    }

    fn to_graphql_type_name(&self, s: &str) -> String {
        // Replace underscores with nothing and convert to PascalCase
        s.replace("_", "").to_case(Case::Pascal)
    }
}
