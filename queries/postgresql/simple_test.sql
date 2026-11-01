-- @name: simple_test
-- @description: Simple test query with parameters
-- @kind: query

SELECT 
    {{input_value}}::int as id,
    'hello' as message,
    NOW() as timestamp
