#!/bin/bash

# Example: Introspect PostgreSQL and generate OpenDD

# Load database URL from .env
if [ -f ../../.env ]; then
    export $(grep -v '^#' ../../.env | xargs)
fi

DB_URI="${POSTGRES_DATABASE_URL:-postgresql://flexos_admin:J9a322G340yLbPQ0iA@localhost:5432/flexos}"

curl -X POST http://localhost:3007/introspect \
  -H "Content-Type: application/json" \
  -d "{
    \"connection_uri\": \"$DB_URI\",
    \"output_dir\": \"./static/postgres\",
    \"generate_metadata\": true,
    \"include_tables\": [],
    \"exclude_tables\": [\"migrations\", \"schema_migrations\"],
    \"connector_name\": \"postgres\",
    \"connector_url\": \"http://app_core:8080\",
    \"subgraph\": \"app\",
    \"enable_permissions\": true,
    \"admin_role\": \"admin\",
    \"enable_subscriptions\": true,
    \"polling_interval_ms\": 1000
  }" | jq .
