use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;
use sha2::{Sha256, Digest};

/// Cached metadata và schema đã build
#[derive(Clone)]
pub struct CachedMetadata {
    pub metadata: Arc<metadata_resolve::Metadata>,
    pub schema: Arc<lang_graphql::schema::Schema<graphql_schema::GDS>>,
    pub timestamp: std::time::SystemTime,
    pub tables_count: usize,
}

/// Cache layer cho metadata - lưu trữ metadata đã introspect
pub struct MetadataCache {
    cache: RwLock<HashMap<String, CachedMetadata>>,
}

impl MetadataCache {
    pub fn new() -> Self {
        Self {
            cache: RwLock::new(HashMap::new()),
        }
    }

    /// Insert metadata và schema vào cache
    pub async fn insert(
        &self,
        key: String,
        metadata: Arc<metadata_resolve::Metadata>,
        schema: Arc<lang_graphql::schema::Schema<graphql_schema::GDS>>,
        tables_count: usize,
    ) {
        let mut cache = self.cache.write().await;
        cache.insert(key, CachedMetadata {
            metadata,
            schema,
            timestamp: std::time::SystemTime::now(),
            tables_count,
        });
        tracing::info!("✅ Metadata cache updated: {} tables", tables_count);
    }

    /// Get cached metadata by key
    pub async fn get(&self, key: &str) -> Option<CachedMetadata> {
        let cache = self.cache.read().await;
        cache.get(key).cloned()
    }

    /// List all cached keys with metadata
    pub async fn list(&self) -> Vec<(String, usize, std::time::SystemTime)> {
        let cache = self.cache.read().await;
        cache.iter()
            .map(|(k, v)| (k.clone(), v.tables_count, v.timestamp))
            .collect()
    }

    /// Clear all cache
    pub async fn clear(&self) {
        let mut cache = self.cache.write().await;
        cache.clear();
        tracing::info!("Metadata cache cleared");
    }
}

/// Compute cache key from connection URI
pub fn compute_cache_key(connection_uri: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(connection_uri.as_bytes());
    format!("{:x}", hasher.finalize())
}
