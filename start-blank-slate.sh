#!/bin/bash
set -e

# Start engine in "blank slate" mode
# 1. Engine starts with minimal empty metadata
# 2. Call /introspect to generate metadata in-memory
# 3. GraphQL uses in-memory metadata cache

echo "🚀 Starting Hasura v3 Engine (Blank Slate Mode)"
echo ""

# Step 1: Create minimal empty metadata
echo "Step 1: Creating minimal metadata stub..."
cat > /tmp/minimal_metadata.json <<'EOF'
{
  "version": "v2",
  "flags": {
    "require_graphql_config": false
  },
  "subgraphs": [
    {
      "name": "app",
      "objects": []
    }
  ]
}
EOF
echo "  ✓ Minimal metadata created"
echo ""

# Step 2: Start engine with minimal metadata
echo "Step 2: Starting engine with empty state..."
CONNECTION_URI="${POSTGRES_DATABASE_URL}" \
RUST_LOG=info,data_connector_layer=debug \
./target/release/engine \
  --metadata-path /tmp/minimal_metadata.json \
  --host 0.0.0.0 \
  --port 3000 \
  --otlp-endpoint http://localhost:4317 \
  --expose-internal-errors \
  --enable-direct-ndc \
  > /tmp/engine_blank.log 2>&1 &

ENGINE_PID=$!
echo "  Engine PID: $ENGINE_PID"

# Wait for engine to be ready
sleep 3

if ! curl -s http://localhost:3000/health > /dev/null 2>&1; then
  echo "❌ Engine failed to start"
  tail -20 /tmp/engine_blank.log
  exit 1
fi

echo "  ✓ Engine ready (no metadata loaded yet)"
echo ""

# Step 3: Call /introspect to generate metadata in-memory
echo "Step 3: Calling /introspect to generate metadata in-memory..."
INTROSPECT_RESULT=$(curl -s -X POST http://localhost:3000/introspect \
  -H "Content-Type: application/json" \
  -d '{
    "connection_uri": "'"${POSTGRES_DATABASE_URL}"'",
    "output_dir": "./static/metadata_generated",
    "generate_metadata": true,
    "include_tables": [],
    "mutations_version": "v2"
  }')

if echo "$INTROSPECT_RESULT" | jq -e '.success == true' > /dev/null 2>&1; then
  TABLES_COUNT=$(echo "$INTROSPECT_RESULT" | jq -r '.tables_count // 0')
  echo "  ✓ Introspection complete: $TABLES_COUNT tables"
  echo "  ✓ Metadata cached in-memory"
else
  echo "❌ Introspection failed"
  echo "$INTROSPECT_RESULT" | jq .
  kill $ENGINE_PID 2>/dev/null || true
  exit 1
fi
echo ""

# Step 4: Test GraphQL (uses in-memory metadata)
echo "Step 4: Testing GraphQL (using in-memory metadata)..."
QUERIES_COUNT=$(curl -s http://localhost:3000/graphql \
  -H "Content-Type: application/json" \
  -d '{"query":"{ __type(name: \"Query\") { fields { name } } }"}' \
  | jq -r '.data.__type.fields | length')

echo "  ✓ GraphQL API ready"
echo "  ✓ Available queries: $QUERIES_COUNT"
echo ""

echo "════════════════════════════════════════════════════════════"
echo "✅ ENGINE RUNNING (In-Memory Metadata Mode)"
echo "════════════════════════════════════════════════════════════"
echo ""
echo "Summary:"
echo "  • Engine PID: $ENGINE_PID"
echo "  • GraphQL endpoint: http://localhost:3000/graphql"
echo "  • Metadata: IN-MEMORY (from /introspect)"
echo "  • Tables introspected: $TABLES_COUNT"
echo "  • GraphQL queries: $QUERIES_COUNT"
echo ""
echo "Notes:"
echo "  • Metadata is stored IN-MEMORY only"
echo "  • Files in ./static/metadata_generated/ are just artifacts"
echo "  • Engine uses MetadataCache (not files)"
echo ""
echo "To stop: kill $ENGINE_PID"
echo "View logs: tail -f /tmp/engine_blank.log"
echo ""

# Keep engine running
wait $ENGINE_PID
