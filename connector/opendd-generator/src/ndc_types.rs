use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchemaResponse {
    pub schema: Schema,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Schema {
    pub scalar_types: HashMap<String, ScalarType>,
    pub object_types: HashMap<String, ObjectType>,
    pub collections: Vec<CollectionInfo>,
    pub functions: Vec<FunctionInfo>,
    pub procedures: Vec<ProcedureInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScalarType {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub representation: Option<TypeRepresentation>,
    #[serde(default)]
    pub aggregate_functions: HashMap<String, AggregateFunctionDefinition>,
    #[serde(default)]
    pub comparison_operators: HashMap<String, ComparisonOperatorDefinition>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum TypeRepresentation {
    Boolean,
    String,
    Int8,
    Int16,
    Int32,
    Int64,
    Float32,
    Float64,
    BigDecimal,
    BigInteger,
    Date,
    Timestamp,
    #[serde(rename = "timestamptz")]
    TimestampTz,
    Uuid,
    Json,
    Enum { one_of: Vec<String> },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum AggregateFunctionDefinition {
    Custom { result_type: Type },
    Max,
    Min,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ComparisonOperatorDefinition {
    Equal,
    In,
    LessThan,
    LessThanOrEqual,
    GreaterThan,
    GreaterThanOrEqual,
    Custom { argument_type: Type },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObjectType {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub fields: HashMap<String, ObjectField>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObjectField {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(rename = "type")]
    pub field_type: Type,
    #[serde(default)]
    pub arguments: HashMap<String, ArgumentInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Type {
    Named { name: String },
    Nullable { underlying_type: Box<Type> },
    Array { element_type: Box<Type> },
    Predicate { object_type_name: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArgumentInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(rename = "type")]
    pub argument_type: Type,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollectionInfo {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub arguments: HashMap<String, ArgumentInfo>,
    #[serde(rename = "type")]
    pub collection_type: String,
    #[serde(default)]
    pub uniqueness_constraints: HashMap<String, UniquenessConstraint>,
    #[serde(default)]
    pub foreign_keys: HashMap<String, ForeignKeyConstraint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UniquenessConstraint {
    pub unique_columns: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForeignKeyConstraint {
    pub foreign_collection: String,
    pub column_mapping: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionInfo {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub arguments: HashMap<String, ArgumentInfo>,
    pub result_type: Type,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcedureInfo {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub arguments: HashMap<String, ArgumentInfo>,
    pub result_type: Type,
}
