-- @name: get_authors_with_book_count
-- @description: Get authors with their book counts
-- @kind: query

SELECT 
    a.id,
    a.name,
    a.email,
    COUNT(b.id) as book_count
FROM authors a
LEFT JOIN books b ON a.id = b.author_id
WHERE a.created_at > {{since_date}}
GROUP BY a.id, a.name, a.email
HAVING COUNT(b.id) >= {{min_books}}
ORDER BY book_count DESC
LIMIT {{limit}};
