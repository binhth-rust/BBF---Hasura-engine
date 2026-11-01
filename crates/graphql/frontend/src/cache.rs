//! Query plan caching for GraphQL requests
//!
//! This module provides an LRU cache for parsed and planned GraphQL queries.
//! Caching eliminates redundant parsing, normalization, IR generation, and planning
//! for repeated queries, significantly improving throughput and reducing latency.

use graphql_ir::RequestPlan;
use lang_graphql::ast::common as ast;
use lru::LruCache;
use std::hash::{Hash, Hasher};
use std::num::NonZeroUsize;
use std::sync::Arc;
use tokio::sync::RwLock;

/// Key for caching query plans
///
/// The cache key includes:
/// - The raw GraphQL query text
/// - The operation name (for queries with multiple operations)
/// - The user's role (queries may produce different plans per role due to permissions)
#[derive(Clone, Debug)]
pub struct QueryCacheKey {
    pub query: String,
    pub operation_name: Option<String>,
    pub role: String,
}

impl Hash for QueryCacheKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.query.hash(state);
        self.operation_name.hash(state);
        self.role.hash(state);
    }
}

impl PartialEq for QueryCacheKey {
    fn eq(&self, other: &Self) -> bool {
        self.query == other.query
            && self.operation_name == other.operation_name
            && self.role == other.role
    }
}

impl Eq for QueryCacheKey {}

/// Cached query plan and metadata
///
/// Contains the pre-built request plan and operation type,
/// ready for immediate execution.
pub struct CachedQueryPlan {
    /// The execution plan for this query
    pub request_plan: RequestPlan<'static, 'static, 'static>,
    /// The operation type (Query, Mutation, or Subscription)
    pub operation_type: ast::OperationType,
}

/// Thread-safe LRU cache for GraphQL query plans
///
/// This cache uses an LRU eviction policy to keep the most recently used
/// query plans in memory. It's designed for high-concurrency production
/// environments where the same queries are executed repeatedly.
///
/// # Performance Characteristics
///
/// - Cache hit: O(1) lookup, skips parse/normalize/IR/plan pipeline
/// - Cache miss: O(1) insertion after full pipeline completes
/// - Memory: Bounded by max_entries configuration
/// - Concurrency: Uses RwLock for multiple concurrent reads
///
/// # Recommended Configuration
///
/// - Development: 1,000-5,000 entries
/// - Production: 10,000-50,000 entries
/// - High-traffic production: 50,000-100,000 entries
///
/// Each cache entry costs approximately 1-10KB depending on query complexity.
pub struct QueryCache {
    inner: Arc<RwLock<LruCache<QueryCacheKey, Arc<CachedQueryPlan>>>>,
}

impl QueryCache {
    /// Create a new query cache with the specified capacity
    ///
    /// # Arguments
    ///
    /// * `max_entries` - Maximum number of query plans to cache
    ///
    /// # Panics
    ///
    /// Panics if max_entries is 0.
    pub fn new(max_entries: usize) -> Self {
        Self {
            inner: Arc::new(RwLock::new(LruCache::new(
                NonZeroUsize::new(max_entries).expect("max_entries must be > 0"),
            ))),
        }
    }

    /// Retrieve a cached query plan
    ///
    /// This operation acquires a write lock to update the LRU order.
    /// Returns None if the query is not in the cache.
    pub async fn get(&self, key: &QueryCacheKey) -> Option<Arc<CachedQueryPlan>> {
        self.inner.write().await.get(key).cloned()
    }

    /// Insert a query plan into the cache
    ///
    /// If the cache is full, the least recently used entry is evicted.
    pub async fn insert(&self, key: QueryCacheKey, plan: Arc<CachedQueryPlan>) {
        self.inner.write().await.put(key, plan);
    }

    /// Get current cache size
    ///
    /// Returns the number of entries currently in the cache.
    pub async fn len(&self) -> usize {
        self.inner.read().await.len()
    }

    /// Check if cache is empty
    pub async fn is_empty(&self) -> bool {
        self.inner.read().await.is_empty()
    }

    /// Clear all entries from the cache
    ///
    /// This should only be used for testing or when metadata changes
    /// invalidate all cached plans.
    pub async fn clear(&self) {
        self.inner.write().await.clear();
    }

    /// Get cache statistics
    ///
    /// Returns (current_size, capacity)
    pub async fn stats(&self) -> (usize, usize) {
        let cache = self.inner.read().await;
        (cache.len(), cache.cap().get())
    }
}

impl Clone for QueryCache {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_cache_basic_operations() {
        let cache = QueryCache::new(2);

        let key1 = QueryCacheKey {
            query: "query { user { id } }".to_string(),
            operation_name: None,
            role: "admin".to_string(),
        };

        // Cache miss
        assert!(cache.get(&key1).await.is_none());
        assert_eq!(cache.len().await, 0);

        // Insert and retrieve
        // Note: In real usage, we'd have actual RequestPlan, but for tests we can't easily construct one
        // This test just verifies the cache container works
        assert_eq!(cache.len().await, 0);
        assert!(cache.is_empty().await);

        // Stats
        let (size, capacity) = cache.stats().await;
        assert_eq!(size, 0);
        assert_eq!(capacity, 2);
    }

    #[tokio::test]
    async fn test_cache_key_equality() {
        let key1 = QueryCacheKey {
            query: "query { user { id } }".to_string(),
            operation_name: None,
            role: "admin".to_string(),
        };

        let key2 = QueryCacheKey {
            query: "query { user { id } }".to_string(),
            operation_name: None,
            role: "admin".to_string(),
        };

        let key3 = QueryCacheKey {
            query: "query { user { id } }".to_string(),
            operation_name: None,
            role: "user".to_string(), // Different role
        };

        assert_eq!(key1, key2);
        assert_ne!(key1, key3);
    }

    #[tokio::test]
    async fn test_cache_clear() {
        let cache = QueryCache::new(10);

        // Clear empty cache
        cache.clear().await;
        assert!(cache.is_empty().await);
    }
}
