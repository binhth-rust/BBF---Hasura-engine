-- @name: get_authors_by_name
-- @description: Get authors filtered by name pattern
-- @kind: query

SELECT 
    id,
    name,
    email,
    created_at
FROM authors
WHERE name ILIKE '%' || {{name_pattern}} || '%'
ORDER BY name
LIMIT {{limit}};
