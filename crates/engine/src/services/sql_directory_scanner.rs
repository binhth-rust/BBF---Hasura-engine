use std::path::{Path, PathBuf};
use tokio::fs;

use super::database_detector::DatabaseType;

pub struct SqlDirectoryScanner {
    base_directory: PathBuf,
    database_type: DatabaseType,
}

impl SqlDirectoryScanner {
    pub fn new(base_directory: PathBuf, database_type: DatabaseType) -> Self {
        Self {
            base_directory,
            database_type,
        }
    }

    /// Get the database-specific directory path
    pub fn get_database_directory(&self) -> PathBuf {
        self.base_directory
            .join(self.database_type.directory_name())
    }

    /// Scan for SQL files in database-specific directory
    pub async fn scan(&self) -> Result<Vec<SqlFileInfo>, String> {
        let db_dir = self.get_database_directory();

        // Check if database-specific directory exists
        if !db_dir.exists() {
            return Err(format!(
                "Database-specific directory not found: {}\nExpected directory for {} queries.",
                db_dir.display(),
                self.database_type.display_name()
            ));
        }

        self.scan_directory_recursive(&db_dir).await
    }

    /// Recursively scan directory for .sql files
    fn scan_directory_recursive<'a>(
        &'a self,
        dir: &'a Path,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<Vec<SqlFileInfo>, String>>
                + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            let mut sql_files = Vec::new();

            let mut entries = fs::read_dir(dir)
                .await
                .map_err(|e| format!("Failed to read directory {}: {}", dir.display(), e))?;

            while let Some(entry) = entries
                .next_entry()
                .await
                .map_err(|e| format!("Failed to read entry: {}", e))?
            {
                let path = entry.path();
                let metadata = entry
                    .metadata()
                    .await
                    .map_err(|e| format!("Failed to read metadata: {}", e))?;

                if metadata.is_file() {
                    if let Some(ext) = path.extension() {
                        if ext == "sql" {
                            sql_files.push(SqlFileInfo {
                                path: path.clone(),
                                relative_path: path
                                    .strip_prefix(&self.base_directory)
                                    .unwrap_or(&path)
                                    .to_path_buf(),
                                database_type: self.database_type,
                            });
                        }
                    }
                } else if metadata.is_dir() {
                    // Recursive scan
                    let sub_files = self.scan_directory_recursive(&path).await?;
                    sql_files.extend(sub_files);
                }
            }

            Ok(sql_files)
        })
    }

    /// Check if a directory exists for the given database type
    pub fn check_database_directory_exists(&self) -> bool {
        self.get_database_directory().exists()
    }

    /// List all available database directories
    pub async fn list_available_database_directories(
        base_directory: &Path,
    ) -> Result<Vec<DatabaseType>, String> {
        let mut available = Vec::new();

        let mut entries = fs::read_dir(base_directory)
            .await
            .map_err(|e| format!("Failed to read directory: {}", e))?;

        while let Some(entry) = entries
            .next_entry()
            .await
            .map_err(|e| format!("Failed to read entry: {}", e))?
        {
            let path = entry.path();

            if path.is_dir() {
                if let Some(dir_name) = path.file_name().and_then(|s| s.to_str()) {
                    match dir_name {
                        "postgresql" | "postgres" => available.push(DatabaseType::PostgreSQL),
                        "mssql" | "sqlserver" => available.push(DatabaseType::MsSql),
                        "mysql" => available.push(DatabaseType::MySql),
                        _ => {} // Ignore other directories
                    }
                }
            }
        }

        Ok(available)
    }
}

#[derive(Debug, Clone)]
pub struct SqlFileInfo {
    pub path: PathBuf,
    pub relative_path: PathBuf,
    pub database_type: DatabaseType,
}

impl SqlFileInfo {
    /// Get query name from file path
    pub fn get_query_name(&self) -> String {
        self.path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown")
            .to_string()
    }

    /// Get namespace from directory structure
    /// e.g., postgresql/authors/get_by_name.sql → "authors"
    pub fn get_namespace(&self) -> Option<String> {
        let db_dir = self.database_type.directory_name();

        // Get path relative to database directory
        let rel_str = self.relative_path.to_string_lossy();

        // Remove database directory prefix
        if let Some(after_db) = rel_str.strip_prefix(&format!("{}/", db_dir)) {
            // Get directory part (everything before filename)
            let parts: Vec<&str> = after_db.split('/').collect();
            if parts.len() > 1 {
                // Join all parts except the filename
                return Some(parts[..parts.len() - 1].join("/"));
            }
        }

        None
    }

    /// Get fully qualified name with namespace
    /// e.g., "authors/get_by_name" or just "get_by_name"
    pub fn get_qualified_name(&self) -> String {
        if let Some(namespace) = self.get_namespace() {
            format!("{}_{}", namespace.replace('/', "_"), self.get_query_name())
        } else {
            self.get_query_name()
        }
    }
}
