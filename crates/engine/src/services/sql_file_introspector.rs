use std::path::Path;
use std::fs;

use super::database_detector::DatabaseType;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NativeQueryKind {
    Query,
    Mutation,
}

#[derive(Debug)]
pub struct SqlFileMetadata {
    pub name: String,
    pub kind: NativeQueryKind,
    pub description: Option<String>,
    pub database_type: Option<DatabaseType>,
    pub tags: Vec<String>,
}

#[derive(Debug)]
pub struct ParameterHint {
    pub name: String,
    pub type_hint: Option<String>,
    pub nullable: bool,
    pub default_value: Option<String>,
}

/// Parse SQL file and extract metadata from comments
pub fn parse_sql_file(file_path: &Path) -> Result<(String, SqlFileMetadata), String> {
    let content = fs::read_to_string(file_path)
        .map_err(|e| format!("Failed to read {}: {}", file_path.display(), e))?;

    let mut metadata = SqlFileMetadata {
        name: file_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown")
            .to_string(),
        kind: NativeQueryKind::Query,
        description: None,
        database_type: None,
        tags: Vec::new(),
    };

    let mut sql_lines = Vec::new();

    // Parse comments for metadata
    for line in content.lines() {
        let trimmed = line.trim();

        if trimmed.starts_with("-- @name:") {
            metadata.name = trimmed
                .strip_prefix("-- @name:")
                .unwrap()
                .trim()
                .to_string();
        } else if trimmed.starts_with("-- @kind:") {
            let kind_str = trimmed.strip_prefix("-- @kind:").unwrap().trim();
            metadata.kind = match kind_str {
                "mutation" => NativeQueryKind::Mutation,
                _ => NativeQueryKind::Query,
            };
        } else if trimmed.starts_with("-- @description:") {
            metadata.description = Some(
                trimmed
                    .strip_prefix("-- @description:")
                    .unwrap()
                    .trim()
                    .to_string(),
            );
        } else if trimmed.starts_with("-- @tags:") {
            metadata.tags = trimmed
                .strip_prefix("-- @tags:")
                .unwrap()
                .split(',')
                .map(|s| s.trim().to_string())
                .collect();
        } else if !trimmed.starts_with("--") {
            sql_lines.push(line);
        }
    }

    let sql = sql_lines.join("\n");

    // Auto-detect kind if not specified
    if metadata.kind == NativeQueryKind::Query {
        let sql_upper = sql.to_uppercase();
        if sql_upper.contains("INSERT ")
            || sql_upper.contains("UPDATE ")
            || sql_upper.contains("DELETE ")
        {
            metadata.kind = NativeQueryKind::Mutation;
        }
    }

    // Check filename convention for kind
    if file_path
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.contains(".mutation."))
        .unwrap_or(false)
    {
        metadata.kind = NativeQueryKind::Mutation;
    }

    Ok((sql, metadata))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    #[test]
    fn test_parse_sql_file_with_metadata() {
        let mut temp_file = NamedTempFile::new().unwrap();
        writeln!(
            temp_file,
            "-- @name: get_users\n-- @description: Get all users\n-- @kind: query\nSELECT * FROM users;"
        )
        .unwrap();

        let (sql, metadata) = parse_sql_file(temp_file.path()).unwrap();

        assert_eq!(metadata.name, "get_users");
        assert_eq!(metadata.description, Some("Get all users".to_string()));
        assert!(matches!(metadata.kind, NativeQueryKind::Query));
        assert!(sql.contains("SELECT * FROM users"));
    }

    #[test]
    fn test_auto_detect_mutation() {
        let mut temp_file = NamedTempFile::new().unwrap();
        writeln!(
            temp_file,
            "-- Query that modifies data\nINSERT INTO users (name) VALUES ('John');"
        )
        .unwrap();

        let (_, metadata) = parse_sql_file(temp_file.path()).unwrap();

        assert!(matches!(metadata.kind, NativeQueryKind::Mutation));
    }
}
