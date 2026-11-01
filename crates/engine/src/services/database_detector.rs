use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DatabaseType {
    #[serde(rename = "postgresql")]
    PostgreSQL,
    #[serde(rename = "mssql")]
    MsSql,
    #[serde(rename = "mysql")]
    MySql,
}

impl DatabaseType {
    /// Detect database type from connection string
    pub fn from_connection_string(connection_string: &str) -> Result<Self, String> {
        if connection_string.starts_with("postgresql://")
            || connection_string.starts_with("postgres://")
        {
            Ok(DatabaseType::PostgreSQL)
        } else if connection_string.starts_with("sqlserver://")
            || connection_string.starts_with("mssql://")
        {
            Ok(DatabaseType::MsSql)
        } else if connection_string.starts_with("mysql://") {
            Ok(DatabaseType::MySql)
        } else {
            Err(format!(
                "Unknown database type in connection string: {}",
                connection_string
            ))
        }
    }

    /// Get directory name for this database type
    pub fn directory_name(&self) -> &'static str {
        match self {
            DatabaseType::PostgreSQL => "postgresql",
            DatabaseType::MsSql => "mssql",
            DatabaseType::MySql => "mysql",
        }
    }

    /// Get human-readable name
    pub fn display_name(&self) -> &'static str {
        match self {
            DatabaseType::PostgreSQL => "PostgreSQL",
            DatabaseType::MsSql => "Microsoft SQL Server",
            DatabaseType::MySql => "MySQL",
        }
    }

    /// Get parameter syntax for this database
    pub fn param_placeholder(&self, index: usize) -> String {
        match self {
            DatabaseType::PostgreSQL => format!("${}", index),
            DatabaseType::MsSql => format!("@p{}", index),
            DatabaseType::MySql => "?".to_string(),
        }
    }
}

impl std::fmt::Display for DatabaseType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.directory_name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_detect_postgresql() {
        let db_type =
            DatabaseType::from_connection_string("postgresql://user:pass@localhost:5432/mydb")
                .unwrap();
        assert_eq!(db_type, DatabaseType::PostgreSQL);
        assert_eq!(db_type.directory_name(), "postgresql");
    }

    #[test]
    fn test_detect_mssql() {
        let db_type =
            DatabaseType::from_connection_string("sqlserver://user:pass@localhost:1433/mydb")
                .unwrap();
        assert_eq!(db_type, DatabaseType::MsSql);
        assert_eq!(db_type.directory_name(), "mssql");
    }

    #[test]
    fn test_detect_mysql() {
        let db_type =
            DatabaseType::from_connection_string("mysql://user:pass@localhost:3306/mydb").unwrap();
        assert_eq!(db_type, DatabaseType::MySql);
        assert_eq!(db_type.directory_name(), "mysql");
    }
}
