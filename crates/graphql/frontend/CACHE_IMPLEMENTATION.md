# Query Cache Implementation Plan

## Current Status: BLOCKED by Lifetime Constraints

### Problem

The current codebase structure makes query plan caching difficult due to lifetime constraints:

```rust
pub enum RequestPlan<'n, 's, 'ir> {
    QueryPlan(QueryPlan<'n, 's, 'ir>),
    MutationPlan(MutationPlan<'n, 's>),
    SubscriptionPlan(ast::Alias, SubscriptionPlan<'n, 's>),
}
```

These lifetime parameters (`'n`, `'s`, `'ir`) tie the plan to:
- `'n`: Normalized request lifetime
- `'s`: Schema/metadata lifetime  
- `'ir`: Intermediate representation lifetime

**Cannot be stored in cache** because:
1. Cache requires `'static` lifetime
2. Borrowing from request-scoped data
3. References to schema (which could be reloaded)

### Attempted Solutions

#### 1. ❌ Direct Caching (Blocked)
```rust
// Doesn't work - lifetime mismatch
pub struct CachedQueryPlan {
    pub request_plan: RequestPlan<'static, 'static, 'static>,
}
```

#### 2. ❌ Clone-based Caching (Blocked)
- `RequestPlan` doesn't implement `Clone`
- Would require deep cloning of all nested structures
- Many nested types don't implement `Clone` either

### Viable Solutions

#### Solution 1: Cache Serialized Plans (Recommended)

**Approach:** Serialize `RequestPlan` to bytes, cache the bytes, deserialize on cache hit.

**Pros:**
- ✅ No lifetime issues
- ✅ Can use any cache backend (memory, Redis, etc.)
- ✅ Shareable across processes

**Cons:**
- ⚠️ Requires `RequestPlan` to be `Serialize + Deserialize`
- ⚠️ Serialization/deserialization overhead (~0.5-2ms)

**Implementation:**
```rust
use serde::{Deserialize, Serialize};

pub struct QueryCache {
    cache: Arc<RwLock<LruCache<QueryCacheKey, Vec<u8>>>>,
}

impl QueryCache {
    pub async fn get_plan<'n, 's, 'ir>(
        &self,
        key: &QueryCacheKey,
    ) -> Option<RequestPlan<'n, 's, 'ir>> {
        let bytes = self.cache.write().await.get(key)?;
        bincode::deserialize(bytes).ok()
    }
    
    pub async fn put_plan(&self, key: QueryCacheKey, plan: &RequestPlan<'_, '_, '_>) {
        if let Ok(bytes) = bincode::serialize(plan) {
            self.cache.write().await.put(key, bytes);
        }
    }
}
```

**Requirements:**
1. Add `#[derive(Serialize, Deserialize)]` to `RequestPlan` and all nested types
2. Add `serde` and `bincode` dependencies
3. Handle serialization errors gracefully

#### Solution 2: Cache at SQL Level

**Approach:** Skip GraphQL plan caching, cache prepared SQL statements instead.

**Location:** `ndc-postgres` connector level

**Pros:**
- ✅ No lifetime issues
- ✅ Closer to actual bottleneck (SQL generation)
- ✅ Works with existing code

**Cons:**
- ⚠️ Still pays cost for parse/normalize/IR generation
- ⚠️ Only helps NDC-level execution

**Implementation:**
```rust
// In ndc-postgres
pub struct SqlStatementCache {
    cache: Arc<RwLock<LruCache<String, PreparedStatement>>>,
}
```

#### Solution 3: Cache at Parse/Normalize Level

**Approach:** Cache the parsed AST and normalized request, but not the full plan.

**Pros:**
- ✅ Eliminates parse overhead (biggest win: ~40-60% of processing time)
- ✅ Simpler to implement (AST is easier to serialize)

**Cons:**
- ⚠️ Still need to run IR generation and planning
- ⚠️ Reduces but doesn't eliminate overhead

**Implementation:**
```rust
pub struct ParsedQueryCache {
    cache: Arc<RwLock<LruCache<String, ExecutableDocument>>>,
}
```

### Recommended Approach: Hybrid

**Phase 1 - Immediate (THIS PR):**
1. ✅ Create cache infrastructure (done)
2. ✅ Add cache hooks in execution path (done)
3. ⚠️ Mark as TODO - cache disabled pending lifetime refactor

**Phase 2 - Short term (1-2 weeks):**
1. Cache parsed AST (biggest win with least complexity)
2. Cache normalized requests if possible
3. Measure impact: expect 40-60% latency reduction

**Phase 3 - Medium term (1-2 months):**
1. Add `Serialize/Deserialize` to `RequestPlan` hierarchy
2. Enable full plan caching
3. Expected additional 20-30% latency reduction

**Phase 4 - Long term (3+ months):**
1. Distributed cache (Redis)
2. Cache invalidation on metadata changes
3. Cache warming strategies

### Metrics to Add

```rust
// Track cache effectiveness
pub struct CacheMetrics {
    pub hits: AtomicU64,
    pub misses: AtomicU64,
    pub evictions: AtomicU64,
    pub serialization_errors: AtomicU64,
}
```

### Testing Strategy

1. **Unit tests**: Cache get/put operations
2. **Integration tests**: Same query executed twice
3. **Load tests**: Cache behavior under high concurrency
4. **Invalidation tests**: Cache clears on metadata reload

## Current Files

- ✅ `cache.rs` - Cache infrastructure (created)
- ✅ `lib.rs` - Export cache types (updated)
- ⚠️ `query.rs` - Cache integration (partial - disabled due to lifetimes)

## Next Steps

1. **Option A (Fast)**: Implement parsed AST caching only
2. **Option B (Complete)**: Add Serde derives to RequestPlan hierarchy
3. **Option C (Alternative)**: Implement SQL statement caching in ndc-postgres

**Recommend: Option A** for immediate production benefit.
