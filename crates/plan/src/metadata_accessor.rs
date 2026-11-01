use crate::{PermissionError, types::PlanState};
use auth_types::SessionVariables;
use metadata_resolve::{
    Conditions, Metadata, ModelPredicate, Qualified,
    QualifiedTypeReference, ValueExpression,
};
use open_dds::{
    commands::CommandName,
    models::ModelName,
    query::ArgumentName,
    relationships::RelationshipName,
    types::{CustomTypeName, FieldName},
    views::ViewName,
};
use std::collections::BTreeMap;

// ---------------------------------------------------------------------------
// Inline replacements for types that used to come from `authorization-rules`
// ---------------------------------------------------------------------------

/// Minimal permission struct — no filter predicates are applied (all access allowed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelPermission<'a> {
    pub filters: Vec<&'a ModelPredicate>,
    pub allow_subscriptions: bool,
    pub argument_presets: BTreeMap<&'a ArgumentName, ArgumentPolicy<'a>>,
}

impl Default for ModelPermission<'_> {
    fn default() -> Self {
        Self::new()
    }
}

impl ModelPermission<'_> {
    pub fn new() -> Self {
        Self {
            filters: vec![],
            allow_subscriptions: false,
            argument_presets: BTreeMap::new(),
        }
    }
}

/// Argument preset policy (value expression or boolean predicate).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArgumentPolicy<'a> {
    ValueExpression {
        argument_type: &'a QualifiedTypeReference,
        value_expression: &'a ValueExpression,
    },
    BooleanExpression {
        predicates: Vec<&'a ModelPredicate>,
    },
}

/// Trivial cache stub — no real caching needed since we skip condition evaluation.
pub struct ConditionCache;

impl Default for ConditionCache {
    fn default() -> Self {
        Self::new()
    }
}

impl ConditionCache {
    pub fn new() -> Self {
        Self
    }
}

// ---------------------------------------------------------------------------
// View types
// ---------------------------------------------------------------------------

// instead of passing around the full `metadata-resolve` ObjectType,
// how small a subset of it can we get away with providing?
#[derive(Debug, Clone)]
pub struct OutputObjectTypeView<'metadata> {
    pub object_type_name: &'metadata Qualified<CustomTypeName>,
    pub fields: BTreeMap<&'metadata FieldName, FieldView<'metadata>>,
    pub relationship_fields:
        BTreeMap<&'metadata RelationshipName, &'metadata metadata_resolve::RelationshipField>,
}

impl OutputObjectTypeView<'_> {
    pub fn get_field(&self, field_name: &FieldName) -> Result<&FieldView<'_>, PermissionError> {
        self.fields
            .get(field_name)
            .ok_or_else(|| PermissionError::ObjectFieldNotFound {
                object_type_name: self.object_type_name.clone(),
                field_name: field_name.clone(),
            })
    }
}

#[derive(Debug, Clone)]
pub struct FieldView<'metadata> {
    pub field_type: &'metadata QualifiedTypeReference,
}

// we have a problem that permissions aren't "baked in" to planning
// so a starter, let's replace direct lookups to the metadata with functions
// that care about permissions
pub fn get_output_object_type<'metadata>(
    metadata: &'metadata Metadata,
    object_type_name: &'metadata Qualified<CustomTypeName>,
    _session_variables: &'_ SessionVariables,
    _plan_state: &mut PlanState,
) -> Result<OutputObjectTypeView<'metadata>, PermissionError> {
    let object_type = metadata.object_types.get(object_type_name).ok_or_else(|| {
        PermissionError::ObjectTypeNotFound {
            object_type_name: object_type_name.clone(),
        }
    })?;

    let fields = object_type
        .object_type
        .fields
        .iter()
        .map(|(field_name, field)| {
            (
                field_name,
                FieldView {
                    field_type: &field.field_type,
                },
            )
        })
        .collect();

    let relationship_fields = object_type.relationship_fields.iter().collect();

    Ok(OutputObjectTypeView {
        object_type_name,
        fields,
        relationship_fields,
    })
}

#[derive(Debug, Clone)]
pub struct InputObjectTypeView<'metadata> {
    pub field_presets: BTreeMap<&'metadata FieldName, &'metadata ValueExpression>,
}

pub fn get_input_object_type<'metadata>(
    metadata: &'metadata Metadata,
    object_type_name: &'metadata Qualified<CustomTypeName>,
    _session_variables: &'_ SessionVariables,
    _plan_state: &mut PlanState,
) -> Result<InputObjectTypeView<'metadata>, PermissionError> {
    let _object_type = metadata.object_types.get(object_type_name).ok_or_else(|| {
        PermissionError::ObjectTypeNotFound {
            object_type_name: object_type_name.clone(),
        }
    })?;
    Ok(InputObjectTypeView {
        field_presets: BTreeMap::new(),
    })
}

#[derive(Debug, Clone)]
pub struct ModelView<'metadata> {
    pub data_type: &'metadata Qualified<CustomTypeName>,
    pub source: &'metadata metadata_resolve::ModelSource,
    pub permission: ModelPermission<'metadata>,
}

// fetch a model from metadata, always allowing access (no permission checks)
pub fn get_model<'metadata>(
    metadata: &'metadata Metadata,
    model_name: &'_ Qualified<ModelName>,
    _session_variables: &'_ SessionVariables,
    _plan_state: &mut PlanState,
) -> Result<ModelView<'metadata>, PermissionError> {
    let model = metadata
        .models
        .get(model_name)
        .ok_or_else(|| PermissionError::ModelNotFound {
            model_name: model_name.clone(),
        })?;
    let model_source = model
        .model
        .source
        .as_ref()
        .ok_or_else(|| PermissionError::ModelHasNoSource {
            model_name: model_name.clone(),
        })?;
    Ok(ModelView {
        data_type: &model.model.data_type,
        source: model_source,
        permission: ModelPermission::new(),
    })
}

pub struct CommandView<'a> {
    pub argument_presets: BTreeMap<&'a ArgumentName, ArgumentPolicy<'a>>,
}

// fetch a command from metadata, always allowing access (no permission checks)
pub fn get_command<'a>(
    metadata: &'a Metadata,
    command_name: &'_ Qualified<CommandName>,
    _session_variables: &'_ SessionVariables,
    _plan_state: &mut PlanState,
) -> Result<CommandView<'a>, PermissionError> {
    let _command = metadata
        .commands
        .get(command_name)
        .ok_or_else(|| PermissionError::CommandNotFound {
            command_name: command_name.clone(),
        })?;
    Ok(CommandView {
        argument_presets: BTreeMap::new(),
    })
}

pub fn can_access_view(
    metadata: &Metadata,
    view_name: &Qualified<ViewName>,
    _session_variables: &SessionVariables,
    _conditions: &Conditions,
    _condition_cache: &mut ConditionCache,
) -> Result<bool, PermissionError> {
    // check view exists but always allow access
    if metadata.views.contains_key(view_name) {
        Ok(true)
    } else {
        Err(PermissionError::ViewNotFound {
            view_name: view_name.clone(),
        })
    }
}
