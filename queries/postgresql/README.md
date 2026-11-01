# PostgreSQL Native Queries

This directory contains native SQL queries for PostgreSQL database.

## Structure

```
postgresql/
├── authors/          # Author-related queries
├── books/            # Book-related queries
└── README.md         # This file
```

## Query Format

Each `.sql` file can include metadata comments:

```sql
-- @name: query_name
-- @description: What this query does
-- @kind: query  # or "mutation"

SELECT * FROM table WHERE column = {{parameter}};
```

## Usage

To introspect and register these queries:

```bash
curl -X POST http://localhost:3000/introspect-native-queries \
  -H "Content-Type: application/json" \
  -d '{"base_directory": "./queries"}'
```

The API will:
1. Auto-detect database type (PostgreSQL) from connection string
2. Scan `queries/postgresql/` directory
3. Parse each SQL file
4. Extract parameters ({{...}})
5. Validate SQL against database
6. Generate metadata with column and parameter types
