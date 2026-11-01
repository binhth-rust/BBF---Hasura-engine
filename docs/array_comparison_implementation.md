# Array Comparison Implementation

## Summary

Implemented support for `ArrayComparison` expressions in the PostgreSQL connector, enabling filtering on array columns like `breadcrumb_names`.

## Changes Made

### File: `connector/ndc-postgres-3.1.0-upgraded/crates/query-engine/translation/src/translation/query/filtering.rs`

**1. Replaced rejection of ArrayComparison (line 279-281):**
```rust
// BEFORE:
models::Expression::ArrayComparison { .. } => Err(Error::CapabilityNotSupported(
    UnsupportedCapabilities::ArrayComparison,
)),

// AFTER:
models::Expression::ArrayComparison { column, comparison } => {
    translate_array_comparison(env, state, current_table_scope, column, comparison)
},
```

**2. Added function `translate_array_comparison` (after line 1085):**
Implements two array operations:
- **`Contains`**: Translates to `value = ANY(array_column)` in PostgreSQL
- **`IsEmpty`**: Translates to `COALESCE(array_length(array_column, 1), 0) = 0`

**3. Added helper function `get_comparison_target_full_type`:**
Extracts the full database type (including array wrapper) for type checking.

## What This Enables

### NDC Spec ArrayComparison Operations

According to NDC spec v0.2.12, `ArrayComparison` supports:

1. **Contains**: Check if array contains a specific value
   ```graphql
   flexcoreViewSitemapTree(
     where: {
       breadcrumbCodes: { _contains: "SCR-SUPER-1" }
     }
   )
   ```
   SQL: `'SCR-SUPER-1' = ANY(breadcrumb_codes)`

2. **IsEmpty**: Check if array is empty
   ```graphql
   flexcoreViewSitemapTree(
     where: {
       breadcrumbCodes: { _is_empty: true }
     }
   )
   ```
   SQL: `COALESCE(array_length(breadcrumb_codes, 1), 0) = 0`

## Limitations

### What This Does NOT Support

The NDC spec `ArrayComparison` **does not** support element-wise operators like:
- `LIKE`/`ILIKE` on array elements (e.g., "find arrays containing element matching '%bảo mật%'")
- `>`, `<`, `>=`, `<=` comparisons on array elements
- Custom operators on array elements

These require a different approach (see "Workarounds" below).

## Testing

### Compilation Status
✅ Successfully compiled with only minor warnings (unused variables in other files)

### Test Commands
```bash
cd connector/ndc-postgres-3.1.0-upgraded

# Check compilation
cargo check --package query-engine-translation

# Run translation tests
cargo test -p query-engine-translation

# Run full test suite
just test
```

## Workarounds for Element-Wise Operations

Since `breadcrumb_names` needs LIKE search on elements (not just `Contains` check), you have three options:

### Option 1: Create Computed Column in View (Recommended)
Add a searchable text column to the view:
```sql
CREATE OR REPLACE VIEW flexcore.view_sitemap_tree AS
SELECT 
  *,
  array_to_string(breadcrumb_names, ' > ') AS breadcrumb_search_text
FROM (
  -- existing view query
) t;
```

Query with:
```graphql
flexcoreViewSitemapTree(
  where: {
    breadcrumbSearchText: { _ilike: "%bảo mật%" }
  }
)
```

### Option 2: Use Native Query with EXISTS + UNNEST
```sql
SELECT * FROM flexcore.view_sitemap_tree
WHERE EXISTS (
  SELECT 1 FROM unnest(breadcrumb_names) AS elem
  WHERE elem ILIKE '%bảo mật%'
);
```

### Option 3: Extend Connector with Custom Operators
Add array element operators by:
1. Define custom comparison operators in metadata for array types
2. Extend `translate_array_comparison` to handle custom operators
3. Generate SQL using EXISTS + UNNEST pattern

## SQL Translation Examples

### Contains Operation
```rust
// Input: breadcrumbCodes._contains("SCR-SUPER-1")
// Output SQL:
'SCR-SUPER-1' = ANY(breadcrumb_codes)
```

### IsEmpty Operation
```rust
// Input: breadcrumbCodes._is_empty
// Output SQL:
COALESCE(array_length(breadcrumb_codes, 1), 0) = 0
```

## Code Review Notes

### Safety
- Type checking via `get_comparison_target_full_type` ensures array operations only apply to array columns
- Returns `InternalError` if ArrayComparison used on non-array type
- Reuses existing `translate_comparison_value` for element type translation

### Performance
- `= ANY(array)` is efficient in PostgreSQL (uses array index if available)
- `array_length` is O(1) in PostgreSQL (stored in array header)

### Risks
- **Untested**: No test cases written yet - needs integration tests
- **Field path traversal**: Simplified implementation doesn't fully traverse composite type field paths (marked as TODO)
- **Metadata sync**: Requires `hasura metadata reload` after connector rebuild

## Next Steps

1. **Write integration tests** in `connector/ndc-postgres-3.1.0-upgraded/crates/query-engine/translation/src/translation/query/filtering.rs`
2. **Test with real data**: Deploy connector and verify GraphQL queries work
3. **Document GraphQL API**: Update API docs with array comparison examples
4. **Consider extending**: Add custom element-wise operators if needed

## Deployment Checklist

- [ ] Run full test suite: `just test`
- [ ] Build connector: `docker build -t ndc-postgres:latest .`
- [ ] Deploy connector
- [ ] Reload Hasura metadata: `hasura metadata reload`
- [ ] Test queries in Hasura Console
- [ ] Update API documentation

## References

- NDC Spec v0.2.12: https://github.com/hasura/ndc-spec/tree/v0.2.12
- PostgreSQL array operators: https://www.postgresql.org/docs/current/functions-array.html
- File changed: `connector/ndc-postgres-3.1.0-upgraded/crates/query-engine/translation/src/translation/query/filtering.rs`
