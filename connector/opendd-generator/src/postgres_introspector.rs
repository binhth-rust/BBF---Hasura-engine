use anyhow::{Context, Result};
use sqlx::{postgres::PgPoolOptions, PgPool, Row};
use std::collections::HashMap;

use crate::ndc_types::*;

pub struct PostgresIntrospector {
    connection_uri: String,
    include_tables: Vec<String>,
    exclude_tables: Vec<String>,
}

impl PostgresIntrospector {
    pub fn new(
        connection_uri: String,
        include_tables: Vec<String>,
        exclude_tables: Vec<String>,
    ) -> Self {
        Self {
            connection_uri,
            include_tables,
            exclude_tables,
        }
    }

    pub async fn introspect(&self) -> Result<Schema> {
        let pool = PgPoolOptions::new()
            .max_connections(5)
            .connect(&self.connection_uri)
            .await
            .context("Failed to connect to PostgreSQL")?;

        // Introspect database schema
        let scalar_types = self.introspect_scalar_types(&pool).await?;
        let object_types = self.introspect_tables(&pool).await?;
        let collections = self.introspect_collections(&pool).await?;
        let functions = self.introspect_functions(&pool).await?;
        let procedures = self.introspect_procedures(&pool).await?;

        Ok(Schema {
            scalar_types,
            object_types,
            collections,
            functions,
            procedures,
        })
    }

    async fn introspect_scalar_types(&self, _pool: &PgPool) -> Result<HashMap<String, ScalarType>> {
        // Standard PostgreSQL scalar types
        let mut scalar_types = HashMap::new();

        // Text types
        scalar_types.insert("text".to_string(), ScalarType {
            representation: Some(TypeRepresentation::String),
            aggregate_functions: HashMap::new(),
            comparison_operators: self.text_comparison_operators(),
        });

        scalar_types.insert("varchar".to_string(), ScalarType {
            representation: Some(TypeRepresentation::String),
            aggregate_functions: HashMap::new(),
            comparison_operators: self.text_comparison_operators(),
        });

        // Integer types
        scalar_types.insert("int2".to_string(), ScalarType {
            representation: Some(TypeRepresentation::Int16),
            aggregate_functions: self.numeric_aggregate_functions(),
            comparison_operators: self.numeric_comparison_operators(),
        });

        scalar_types.insert("int4".to_string(), ScalarType {
            representation: Some(TypeRepresentation::Int32),
            aggregate_functions: self.numeric_aggregate_functions(),
            comparison_operators: self.numeric_comparison_operators(),
        });

        scalar_types.insert("int8".to_string(), ScalarType {
            representation: Some(TypeRepresentation::Int64),
            aggregate_functions: self.numeric_aggregate_functions(),
            comparison_operators: self.numeric_comparison_operators(),
        });

        // Float types
        scalar_types.insert("float4".to_string(), ScalarType {
            representation: Some(TypeRepresentation::Float32),
            aggregate_functions: self.numeric_aggregate_functions(),
            comparison_operators: self.numeric_comparison_operators(),
        });

        scalar_types.insert("float8".to_string(), ScalarType {
            representation: Some(TypeRepresentation::Float64),
            aggregate_functions: self.numeric_aggregate_functions(),
            comparison_operators: self.numeric_comparison_operators(),
        });

        // Boolean
        scalar_types.insert("bool".to_string(), ScalarType {
            representation: Some(TypeRepresentation::Boolean),
            aggregate_functions: HashMap::new(),
            comparison_operators: self.boolean_comparison_operators(),
        });

        // Date/Time types
        scalar_types.insert("date".to_string(), ScalarType {
            representation: Some(TypeRepresentation::Date),
            aggregate_functions: HashMap::new(),
            comparison_operators: self.numeric_comparison_operators(),
        });

        scalar_types.insert("timestamp".to_string(), ScalarType {
            representation: Some(TypeRepresentation::Timestamp),
            aggregate_functions: HashMap::new(),
            comparison_operators: self.numeric_comparison_operators(),
        });

        scalar_types.insert("timestamptz".to_string(), ScalarType {
            representation: Some(TypeRepresentation::TimestampTz),
            aggregate_functions: HashMap::new(),
            comparison_operators: self.numeric_comparison_operators(),
        });

        // UUID
        scalar_types.insert("uuid".to_string(), ScalarType {
            representation: Some(TypeRepresentation::Uuid),
            aggregate_functions: HashMap::new(),
            comparison_operators: self.text_comparison_operators(),
        });

        // JSON
        scalar_types.insert("json".to_string(), ScalarType {
            representation: Some(TypeRepresentation::Json),
            aggregate_functions: HashMap::new(),
            comparison_operators: HashMap::new(),
        });

        scalar_types.insert("jsonb".to_string(), ScalarType {
            representation: Some(TypeRepresentation::Json),
            aggregate_functions: HashMap::new(),
            comparison_operators: HashMap::new(),
        });

        // Numeric
        scalar_types.insert("numeric".to_string(), ScalarType {
            representation: Some(TypeRepresentation::BigDecimal),
            aggregate_functions: self.numeric_aggregate_functions(),
            comparison_operators: self.numeric_comparison_operators(),
        });

        Ok(scalar_types)
    }

    async fn introspect_tables(&self, pool: &PgPool) -> Result<HashMap<String, ObjectType>> {
        let mut object_types = HashMap::new();

        let query = r#"
            SELECT
                t.table_name,
                c.column_name,
                c.data_type,
                c.udt_name,
                c.is_nullable,
                c.column_default,
                pgd.description
            FROM information_schema.tables t
            JOIN information_schema.columns c
                ON t.table_name = c.table_name
                AND t.table_schema = c.table_schema
            LEFT JOIN pg_catalog.pg_statio_all_tables st
                ON t.table_schema = st.schemaname
                AND t.table_name = st.relname
            LEFT JOIN pg_catalog.pg_description pgd
                ON pgd.objoid = st.relid
                AND pgd.objsubid = c.ordinal_position
            WHERE t.table_schema = 'public'
                AND t.table_type = 'BASE TABLE'
            ORDER BY t.table_name, c.ordinal_position
        "#;

        let rows = sqlx::query(query).fetch_all(pool).await?;

        let mut current_table: Option<String> = None;
        let mut current_fields = HashMap::new();

        for row in rows {
            let table_name: String = row.try_get("table_name")?;
            let column_name: String = row.try_get("column_name")?;
            let data_type: String = row.try_get("data_type")?;
            let udt_name: String = row.try_get("udt_name")?;
            let is_nullable: String = row.try_get("is_nullable")?;
            let description: Option<String> = row.try_get("description").ok();

            // Check if we should include/exclude this table
            if !self.should_include_table(&table_name) {
                continue;
            }

            // If we moved to a new table, save the previous one
            if current_table.as_ref() != Some(&table_name) {
                if let Some(prev_table) = current_table.take() {
                    object_types.insert(
                        prev_table.clone(),
                        ObjectType {
                            description: None,
                            fields: current_fields.clone(),
                        },
                    );
                    current_fields.clear();
                }
                current_table = Some(table_name.clone());
            }

            // Map PostgreSQL type to NDC type
            let field_type = self.map_pg_type(&udt_name, &data_type, is_nullable == "YES");

            current_fields.insert(
                column_name.clone(),
                ObjectField {
                    description,
                    field_type,
                    arguments: HashMap::new(),
                },
            );
        }

        // Save the last table
        if let Some(table_name) = current_table {
            object_types.insert(
                table_name,
                ObjectType {
                    description: None,
                    fields: current_fields,
                },
            );
        }

        Ok(object_types)
    }

    async fn introspect_collections(&self, pool: &PgPool) -> Result<Vec<CollectionInfo>> {
        let mut collections = Vec::new();

        let query = r#"
            SELECT
                t.table_name,
                obj_description((quote_ident(t.table_schema)||'.'||quote_ident(t.table_name))::regclass) as table_description
            FROM information_schema.tables t
            WHERE t.table_schema = 'public'
                AND t.table_type = 'BASE TABLE'
            ORDER BY t.table_name
        "#;

        let rows = sqlx::query(query).fetch_all(pool).await?;

        for row in rows {
            let table_name: String = row.try_get("table_name")?;
            let description: Option<String> = row.try_get("table_description").ok();

            if !self.should_include_table(&table_name) {
                continue;
            }

            // Get primary key columns
            let pk_columns = self.get_primary_key_columns(pool, &table_name).await?;

            let mut uniqueness_constraints = HashMap::new();
            if !pk_columns.is_empty() {
                uniqueness_constraints.insert(
                    "primary_key".to_string(),
                    UniquenessConstraint {
                        unique_columns: pk_columns,
                    },
                );
            }

            // Get foreign keys
            let foreign_keys = self.get_foreign_keys(pool, &table_name).await?;

            collections.push(CollectionInfo {
                name: table_name.clone(),
                description,
                arguments: HashMap::new(),
                collection_type: table_name,
                uniqueness_constraints,
                foreign_keys,
            });
        }

        Ok(collections)
    }

    async fn get_primary_key_columns(&self, pool: &PgPool, table_name: &str) -> Result<Vec<String>> {
        let query = r#"
            SELECT kcu.column_name
            FROM information_schema.table_constraints tc
            JOIN information_schema.key_column_usage kcu
                ON tc.constraint_name = kcu.constraint_name
                AND tc.table_schema = kcu.table_schema
            WHERE tc.constraint_type = 'PRIMARY KEY'
                AND tc.table_schema = 'public'
                AND tc.table_name = $1
            ORDER BY kcu.ordinal_position
        "#;

        let rows = sqlx::query(query)
            .bind(table_name)
            .fetch_all(pool)
            .await?;

        let columns = rows
            .iter()
            .map(|row| row.try_get("column_name"))
            .collect::<Result<Vec<String>, _>>()?;

        Ok(columns)
    }

    async fn get_foreign_keys(
        &self,
        pool: &PgPool,
        table_name: &str,
    ) -> Result<HashMap<String, ForeignKeyConstraint>> {
        let query = r#"
            SELECT
                tc.constraint_name,
                kcu.column_name,
                ccu.table_name AS foreign_table_name,
                ccu.column_name AS foreign_column_name
            FROM information_schema.table_constraints AS tc
            JOIN information_schema.key_column_usage AS kcu
                ON tc.constraint_name = kcu.constraint_name
                AND tc.table_schema = kcu.table_schema
            JOIN information_schema.constraint_column_usage AS ccu
                ON ccu.constraint_name = tc.constraint_name
                AND ccu.table_schema = tc.table_schema
            WHERE tc.constraint_type = 'FOREIGN KEY'
                AND tc.table_schema = 'public'
                AND tc.table_name = $1
        "#;

        let rows = sqlx::query(query)
            .bind(table_name)
            .fetch_all(pool)
            .await?;

        let mut foreign_keys = HashMap::new();

        for row in rows {
            let constraint_name: String = row.try_get("constraint_name")?;
            let column_name: String = row.try_get("column_name")?;
            let foreign_table: String = row.try_get("foreign_table_name")?;
            let foreign_column: String = row.try_get("foreign_column_name")?;

            let mut column_mapping = HashMap::new();
            column_mapping.insert(column_name, foreign_column);

            foreign_keys.insert(
                constraint_name,
                ForeignKeyConstraint {
                    foreign_collection: foreign_table,
                    column_mapping,
                },
            );
        }

        Ok(foreign_keys)
    }

    async fn introspect_functions(&self, pool: &PgPool) -> Result<Vec<FunctionInfo>> {
        let query = r#"
            SELECT
                p.proname as function_name,
                pg_get_function_arguments(p.oid) as arguments,
                pg_get_function_result(p.oid) as return_type,
                obj_description(p.oid) as description
            FROM pg_proc p
            JOIN pg_namespace n ON p.pronamespace = n.oid
            WHERE n.nspname = 'public'
                AND p.prokind = 'f'
                AND NOT p.proisagg
            ORDER BY p.proname
        "#;

        let rows = sqlx::query(query).fetch_all(pool).await?;

        let mut functions = Vec::new();

        for row in rows {
            let function_name: String = row.try_get("function_name")?;
            let description: Option<String> = row.try_get("description").ok();

            functions.push(FunctionInfo {
                name: function_name.clone(),
                description,
                arguments: HashMap::new(), // Would parse from pg_get_function_arguments
                result_type: Type::Named {
                    name: "text".to_string(), // Would parse from pg_get_function_result
                },
            });
        }

        Ok(functions)
    }

    async fn introspect_procedures(&self, _pool: &PgPool) -> Result<Vec<ProcedureInfo>> {
        // PostgreSQL procedures (CALL statements)
        // For now, return empty - can be extended later
        Ok(Vec::new())
    }

    fn should_include_table(&self, table_name: &str) -> bool {
        // If include_tables is specified, only include those
        if !self.include_tables.is_empty() {
            return self.include_tables.contains(&table_name.to_string());
        }

        // Otherwise, check exclude list
        !self.exclude_tables.contains(&table_name.to_string())
    }

    fn map_pg_type(&self, udt_name: &str, _data_type: &str, is_nullable: bool) -> Type {
        let base_type = match udt_name {
            "text" | "varchar" | "char" | "bpchar" => Type::Named { name: "text".to_string() },
            "int2" => Type::Named { name: "int2".to_string() },
            "int4" => Type::Named { name: "int4".to_string() },
            "int8" => Type::Named { name: "int8".to_string() },
            "float4" => Type::Named { name: "float4".to_string() },
            "float8" => Type::Named { name: "float8".to_string() },
            "bool" => Type::Named { name: "bool".to_string() },
            "date" => Type::Named { name: "date".to_string() },
            "timestamp" => Type::Named { name: "timestamp".to_string() },
            "timestamptz" => Type::Named { name: "timestamptz".to_string() },
            "uuid" => Type::Named { name: "uuid".to_string() },
            "json" => Type::Named { name: "json".to_string() },
            "jsonb" => Type::Named { name: "jsonb".to_string() },
            "numeric" => Type::Named { name: "numeric".to_string() },
            _ => Type::Named { name: "text".to_string() }, // Default fallback
        };

        if is_nullable {
            Type::Nullable {
                underlying_type: Box::new(base_type),
            }
        } else {
            base_type
        }
    }

    fn text_comparison_operators(&self) -> HashMap<String, ComparisonOperatorDefinition> {
        let mut ops = HashMap::new();
        ops.insert("_eq".to_string(), ComparisonOperatorDefinition::Equal);
        ops.insert("_neq".to_string(), ComparisonOperatorDefinition::Custom {
            argument_type: Type::Named { name: "text".to_string() },
        });
        ops.insert("_like".to_string(), ComparisonOperatorDefinition::Custom {
            argument_type: Type::Named { name: "text".to_string() },
        });
        ops.insert("_ilike".to_string(), ComparisonOperatorDefinition::Custom {
            argument_type: Type::Named { name: "text".to_string() },
        });
        ops.insert("_in".to_string(), ComparisonOperatorDefinition::In);
        ops
    }

    fn numeric_comparison_operators(&self) -> HashMap<String, ComparisonOperatorDefinition> {
        let mut ops = HashMap::new();
        ops.insert("_eq".to_string(), ComparisonOperatorDefinition::Equal);
        ops.insert("_neq".to_string(), ComparisonOperatorDefinition::Custom {
            argument_type: Type::Named { name: "int4".to_string() },
        });
        ops.insert("_gt".to_string(), ComparisonOperatorDefinition::GreaterThan);
        ops.insert("_gte".to_string(), ComparisonOperatorDefinition::GreaterThanOrEqual);
        ops.insert("_lt".to_string(), ComparisonOperatorDefinition::LessThan);
        ops.insert("_lte".to_string(), ComparisonOperatorDefinition::LessThanOrEqual);
        ops.insert("_in".to_string(), ComparisonOperatorDefinition::In);
        ops
    }

    fn boolean_comparison_operators(&self) -> HashMap<String, ComparisonOperatorDefinition> {
        let mut ops = HashMap::new();
        ops.insert("_eq".to_string(), ComparisonOperatorDefinition::Equal);
        ops.insert("_neq".to_string(), ComparisonOperatorDefinition::Custom {
            argument_type: Type::Named { name: "bool".to_string() },
        });
        ops
    }

    fn numeric_aggregate_functions(&self) -> HashMap<String, AggregateFunctionDefinition> {
        let mut funcs = HashMap::new();
        funcs.insert("max".to_string(), AggregateFunctionDefinition::Max);
        funcs.insert("min".to_string(), AggregateFunctionDefinition::Min);
        funcs.insert("sum".to_string(), AggregateFunctionDefinition::Custom {
            result_type: Type::Named { name: "numeric".to_string() },
        });
        funcs.insert("avg".to_string(), AggregateFunctionDefinition::Custom {
            result_type: Type::Named { name: "numeric".to_string() },
        });
        funcs
    }
}
