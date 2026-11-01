/// Minimal auth types for the standalone engine
///
/// These types replace the removed hasura-authn-core crate with simplified
/// versions needed for the /graphql/ndc endpoint to function.

use std::collections::BTreeMap;
use std::fmt;

pub use open_dds::permissions::Role;
pub use open_dds::session_variables::{SessionVariableName, SESSION_VARIABLE_ROLE};

// ─── SessionVariableValue ────────────────────────────────────────────────────
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum SessionVariableValue {
    Unparsed(String),
    Parsed(serde_json::Value),
}

impl SessionVariableValue {
    pub fn new(value: &str) -> Self {
        SessionVariableValue::Unparsed(value.to_string())
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            SessionVariableValue::Unparsed(s) => Some(s.as_str()),
            SessionVariableValue::Parsed(value) => value.as_str(),
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            SessionVariableValue::Unparsed(s) => s.parse::<i64>().ok(),
            SessionVariableValue::Parsed(value) => value.as_i64(),
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            SessionVariableValue::Unparsed(s) => s.parse::<f64>().ok(),
            SessionVariableValue::Parsed(value) => value.as_f64(),
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            SessionVariableValue::Unparsed(s) => s.parse::<bool>().ok(),
            SessionVariableValue::Parsed(value) => value.as_bool(),
        }
    }

    pub fn as_value(&self) -> serde_json::Result<serde_json::Value> {
        match self {
            SessionVariableValue::Unparsed(s) => serde_json::from_str(s),
            SessionVariableValue::Parsed(value) => Ok(value.clone()),
        }
    }
}

impl fmt::Display for SessionVariableValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SessionVariableValue::Unparsed(s) => write!(f, "{}", s),
            SessionVariableValue::Parsed(v) => write!(f, "{}", v),
        }
    }
}

// ─── JsonSessionVariableValue ────────────────────────────────────────────────
#[derive(Debug, serde::Serialize, serde::Deserialize, PartialEq, Clone)]
pub struct JsonSessionVariableValue(pub serde_json::Value);

impl From<JsonSessionVariableValue> for SessionVariableValue {
    fn from(value: JsonSessionVariableValue) -> Self {
        SessionVariableValue::Parsed(value.0)
    }
}

// ─── SessionVariables ────────────────────────────────────────────────────────
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SessionVariables(BTreeMap<SessionVariableName, SessionVariableValue>);

impl SessionVariables {
    pub fn new(map: BTreeMap<SessionVariableName, SessionVariableValue>) -> Self {
        SessionVariables(map)
    }

    pub fn get(&self, session_variable: &SessionVariableName) -> Option<&SessionVariableValue> {
        self.0.get(session_variable)
    }

    pub fn iter(&self) -> std::collections::btree_map::Iter<'_, SessionVariableName, SessionVariableValue> {
        self.0.iter()
    }
}

impl IntoIterator for SessionVariables {
    type Item = (SessionVariableName, SessionVariableValue);
    type IntoIter = std::collections::btree_map::IntoIter<SessionVariableName, SessionVariableValue>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl<'a> IntoIterator for &'a SessionVariables {
    type Item = (&'a SessionVariableName, &'a SessionVariableValue);
    type IntoIter = std::collections::btree_map::Iter<'a, SessionVariableName, SessionVariableValue>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

// ─── Session ────────────────────────────────────────────────────────────────
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Session {
    pub role: Role,
    pub variables: SessionVariables,
}

impl Session {
    /// Create a simple admin session with the given role
    pub fn admin(role: Role) -> Self {
        let mut variables = BTreeMap::new();
        variables.insert(
            SESSION_VARIABLE_ROLE,
            SessionVariableValue::Parsed(serde_json::json!(role.to_string())),
        );

        Session {
            role,
            variables: SessionVariables(variables),
        }
    }
}
