#!/bin/bash

# Example: Introspect PostgreSQL and generate OpenDD

curl -X POST http://localhost:3007/introspect \
  -H "Content-Type: application/json" \
  -d '{
    "connection_uri": "postgresql://flexos_admin:J9a322G340yLbPQ0iA@10.3.16.37:5432/flexos",
    "output_dir": "./static/postgres",
    "generate_metadata": true,
    "include_tables": [],
    "exclude_tables": ["migrations", "schema_migrations"],
    "connector_name": "postgres",
    "connector_url": "http://app_core:8080",
    "subgraph": "app",
    "enable_permissions": true,
    "admin_role": "admin",
    "enable_subscriptions": true,
    "polling_interval_ms": 1000
  }' | jq .
