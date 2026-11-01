/// Parse native query SQL template with {{parameter}} syntax

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NativeQueryPart {
    Text(String),
    Parameter(String),
}

#[derive(Debug, Clone)]
pub struct NativeQueryParts(pub Vec<NativeQueryPart>);

/// Parse SQL template with {{parameter}} syntax
/// Example: "SELECT * FROM users WHERE id = {{user_id}}"
pub fn parse_native_query(sql_template: &str) -> NativeQueryParts {
    let trimmed = sql_template.trim_end();
    let without_semicolon = trimmed.strip_suffix(';').unwrap_or(trimmed);

    let parts: Vec<NativeQueryPart> = without_semicolon
        .split("{{")
        .flat_map(|part| {
            match part.split_once("}}") {
                None => vec![NativeQueryPart::Text(part.to_string())],
                Some((param_name, remaining_text)) => {
                    if remaining_text.is_empty() {
                        vec![NativeQueryPart::Parameter(param_name.to_string())]
                    } else {
                        vec![
                            NativeQueryPart::Parameter(param_name.to_string()),
                            NativeQueryPart::Text(remaining_text.to_string()),
                        ]
                    }
                }
            }
        })
        .collect();

    NativeQueryParts(parts)
}

impl NativeQueryParts {
    /// Convert to executable SQL for PREPARE (replace {{param}} with $1, $2, etc.)
    pub fn to_prepared_sql(&self) -> (String, Vec<String>) {
        let mut sql = String::new();
        let mut param_names = Vec::new();
        let mut param_index = 1;

        for part in &self.0 {
            match part {
                NativeQueryPart::Text(text) => {
                    sql.push_str(text);
                }
                NativeQueryPart::Parameter(param_name) => {
                    sql.push_str(&format!("${}", param_index));
                    param_names.push(param_name.clone());
                    param_index += 1;
                }
            }
        }

        (sql, param_names)
    }

    /// Extract all parameter names from the query
    pub fn get_parameter_names(&self) -> Vec<String> {
        self.0
            .iter()
            .filter_map(|part| {
                if let NativeQueryPart::Parameter(name) = part {
                    Some(name.clone())
                } else {
                    None
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_simple() {
        let parts = parse_native_query("SELECT * FROM users WHERE id = {{user_id}}");
        assert_eq!(parts.0.len(), 3);
        assert!(matches!(parts.0[0], NativeQueryPart::Text(_)));
        assert!(matches!(parts.0[1], NativeQueryPart::Parameter(_)));
    }

    #[test]
    fn test_parse_multiple_params() {
        let sql = "SELECT * FROM users WHERE name = {{name}} AND age > {{min_age}}";
        let parts = parse_native_query(sql);
        let (prepared_sql, params) = parts.to_prepared_sql();

        assert_eq!(
            prepared_sql,
            "SELECT * FROM users WHERE name = $1 AND age > $2"
        );
        assert_eq!(params, vec!["name", "min_age"]);
    }

    #[test]
    fn test_no_parameters() {
        let parts = parse_native_query("SELECT * FROM users");
        let (prepared_sql, params) = parts.to_prepared_sql();

        assert_eq!(prepared_sql, "SELECT * FROM users");
        assert_eq!(params.len(), 0);
    }

    #[test]
    fn test_trailing_semicolon() {
        let parts = parse_native_query("SELECT * FROM users WHERE id = {{user_id}};");
        let (prepared_sql, _) = parts.to_prepared_sql();

        assert_eq!(prepared_sql, "SELECT * FROM users WHERE id = $1");
    }

    #[test]
    fn test_get_parameter_names() {
        let parts = parse_native_query("SELECT * FROM users WHERE name = {{name}} AND age > {{age}} AND status = {{status}}");
        let params = parts.get_parameter_names();

        assert_eq!(params, vec!["name", "age", "status"]);
    }
}
