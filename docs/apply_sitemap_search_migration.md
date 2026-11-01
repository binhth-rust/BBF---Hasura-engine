# Apply Sitemap Search Migration

## Summary

Added `breadcrumb_search_text` column to `flexcore.view_sitemap_tree` for searchable breadcrumb filtering with LIKE/ILIKE operators.

## Changes Made

### File: `/Users/binhth/Downloads/DocHub-OpenSource-main/database/migrations/flexos_009_sitemap_complete_views.sql`

**Added column (line 142):**
```sql
-- ⭐ SEARCHABLE: Flatten breadcrumb array to text for LIKE/ILIKE queries
array_to_string(breadcrumb_names, ' > ') AS breadcrumb_search_text,
```

**Format:** `"Đinh danh & bảo mật > Tổ chức nội bộ > Người dùng cán bộ"`

## How to Apply

### 1. Run Migration SQL

```bash
# Connect to your database
psql -h <host> -U <user> -d <database>

# Run the migration file
\i /Users/binhth/Downloads/DocHub-OpenSource-main/database/migrations/flexos_009_sitemap_complete_views.sql

# Verify the new column
\d+ flexcore.view_sitemap_tree
```

### 2. Test with Raw SQL

```sql
-- Test 1: Search for "bảo mật"
SELECT 
  sitemap_code,
  sitemap_name,
  breadcrumb_search_text,
  depth
FROM flexcore.view_sitemap_tree
WHERE breadcrumb_search_text ILIKE '%bảo mật%'
ORDER BY depth, view_order;

-- Test 2: Search multiple terms
SELECT 
  sitemap_code,
  sitemap_name,
  breadcrumb_search_text
FROM flexcore.view_sitemap_tree
WHERE breadcrumb_search_text ILIKE '%đinh danh%'
  AND breadcrumb_search_text ILIKE '%người dùng%';
```

### 3. Reload Hasura Metadata

```bash
# If using Hasura CLI
hasura metadata reload

# Or via Hasura Console:
# Settings → Reload → Reload All Remote Schemas
```

### 4. Test GraphQL Query

```graphql
query SearchSitemap {
  flexcoreViewSitemapTree(
    where: {
      breadcrumbSearchText: { _ilike: "%bảo mật%" }
    }
    order_by: { depth: asc, viewOrder: asc }
  ) {
    id
    sitemapCode
    sitemapName
    breadcrumbNames
    breadcrumbSearchText
    depth
    pathUrl
    treeLevel
    indentedName
  }
}
```

**Expected Result:**
```json
{
  "data": {
    "flexcoreViewSitemapTree": [
      {
        "id": "a134e2f3-3c73-4206-93e9-84ae26a173b5",
        "sitemapCode": "SCR-SUPER-1",
        "sitemapName": "Đinh danh & bảo mật",
        "breadcrumbNames": ["Đinh danh & bảo mật"],
        "breadcrumbSearchText": "Đinh danh & bảo mật",
        "depth": 0,
        "pathUrl": null,
        "indentedName": "Đinh danh & bảo mật"
      },
      {
        "id": "674fa875-7d69-4c7f-aceb-6d0bef07057a",
        "sitemapCode": "SCR-SUPER-001",
        "sitemapName": "Thiết lập cấu hình",
        "breadcrumbNames": ["Đinh danh & bảo mật", "Thiết lập cấu hình"],
        "breadcrumbSearchText": "Đinh danh & bảo mật > Thiết lập cấu hình",
        "depth": 1,
        "pathUrl": null,
        "indentedName": "  Thiết lập cấu hình"
      }
    ]
  }
}
```

## GraphQL Query Examples

### Example 1: Simple Search
```graphql
{
  flexcoreViewSitemapTree(
    where: { breadcrumbSearchText: { _ilike: "%tổ chức%" } }
  ) {
    sitemapCode
    sitemapName
    breadcrumbSearchText
  }
}
```

### Example 2: Search with Depth Filter
```graphql
{
  flexcoreViewSitemapTree(
    where: {
      _and: [
        { breadcrumbSearchText: { _ilike: "%người dùng%" } }
        { depth: { _eq: 2 } }
      ]
    }
  ) {
    sitemapCode
    sitemapName
    breadcrumbSearchText
    depth
  }
}
```

### Example 3: Multi-term Search
```graphql
{
  flexcoreViewSitemapTree(
    where: {
      _and: [
        { breadcrumbSearchText: { _ilike: "%đinh danh%" } }
        { breadcrumbSearchText: { _ilike: "%cán bộ%" } }
      ]
    }
  ) {
    sitemapCode
    sitemapName
    breadcrumbSearchText
  }
}
```

### Example 4: Search with OR Logic
```graphql
{
  flexcoreViewSitemapTree(
    where: {
      _or: [
        { breadcrumbSearchText: { _ilike: "%bảo mật%" } }
        { breadcrumbSearchText: { _ilike: "%thiết kế%" } }
      ]
    }
  ) {
    sitemapCode
    sitemapName
    breadcrumbSearchText
  }
}
```

## Performance Considerations

### Current Implementation
- **Type:** Computed column (`array_to_string()` called on every query)
- **Performance:** Acceptable for small-medium datasets (<10k rows)
- **Index:** Not indexed (view columns cannot be indexed)

### If Performance Becomes an Issue

**Option 1: Materialized View**
```sql
-- Create materialized view (refreshed manually)
CREATE MATERIALIZED VIEW flexcore.view_sitemap_tree_materialized AS
SELECT * FROM flexcore.view_sitemap_tree;

-- Add index on search column
CREATE INDEX idx_sitemap_search 
ON flexcore.view_sitemap_tree_materialized 
USING gin(to_tsvector('simple', breadcrumb_search_text));

-- Refresh when data changes
REFRESH MATERIALIZED VIEW flexcore.view_sitemap_tree_materialized;
```

**Option 2: Generated Column in Base Table**
```sql
-- Add generated column to base table
ALTER TABLE flexcore.flex_sitemap
ADD COLUMN breadcrumb_path_cache TEXT GENERATED ALWAYS AS (
  -- This requires storing breadcrumb path in base table
  -- More complex, needs trigger to maintain
) STORED;

CREATE INDEX idx_breadcrumb_search 
ON flexcore.flex_sitemap 
USING gin(to_tsvector('simple', breadcrumb_path_cache));
```

**Recommendation:** Start with current implementation. Add materialized view only if query performance degrades.

## Troubleshooting

### Column not showing in GraphQL
```bash
# Reload Hasura metadata
hasura metadata reload

# Track the table/view again
hasura metadata apply
```

### Search not returning results
```sql
-- Check column content
SELECT breadcrumb_search_text 
FROM flexcore.view_sitemap_tree 
LIMIT 5;

-- Check case sensitivity
-- Use ILIKE (case-insensitive) instead of LIKE
WHERE breadcrumb_search_text ILIKE '%search%'
```

### Performance is slow
```sql
-- Check view execution time
EXPLAIN ANALYZE
SELECT * FROM flexcore.view_sitemap_tree
WHERE breadcrumb_search_text ILIKE '%test%';

-- If slow (>100ms for <10k rows), consider materialized view
```

## Rollback

If you need to revert:

```sql
-- Recreate view without breadcrumb_search_text column
CREATE OR REPLACE VIEW flexcore.view_sitemap_tree AS
-- ... (use old view definition without breadcrumb_search_text line)
```

## Next Steps

1. ✅ Apply migration SQL to database
2. ✅ Reload Hasura metadata
3. ✅ Test GraphQL queries
4. ⏳ Monitor query performance
5. ⏳ Update frontend code to use new search field
6. ⏳ Add to API documentation

## Files Changed

- ✅ `/Users/binhth/Downloads/DocHub-OpenSource-main/database/migrations/flexos_009_sitemap_complete_views.sql`
  - Added `breadcrumb_search_text` column
  - Added SQL examples (lines 247-291)
  
- ✅ `docs/array_comparison_implementation.md`
  - Documented connector code changes (for future reference)

## Summary

**Problem:** Cannot search `breadcrumb_names` (text[]) with LIKE operator in GraphQL

**Solution:** Added computed column `breadcrumb_search_text` that flattens array to searchable text

**Result:** Can now use `breadcrumbSearchText: { _ilike: "%search%" }` in GraphQL

**Trade-off:** Small performance overhead (array_to_string on every query) for significant usability gain
