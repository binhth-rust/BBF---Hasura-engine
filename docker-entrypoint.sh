#!/bin/bash
set -e

echo "🚀 Starting Hasura Engine..."

# Create empty metadata file
cat > /tmp/empty-metadata.json << 'EOF'
{
  "version": "v3",
  "subgraphs": []
}
EOF

echo "✅ Empty metadata created"

# Start engine in background
/usr/local/bin/engine "$@" &
ENGINE_PID=$!

echo "⏳ Waiting for engine..."
sleep 3

# Wait for health check
for i in 1 2 3 4 5; do
  if curl -s http://localhost:9090/health > /dev/null 2>&1; then
    echo "✅ Engine ready"
    break
  fi
  sleep 1
done

# Run introspection
echo "🔍 Running introspection..."
OUTPUT_DIR="${POSTGRES_METADATA_PATH:-/app/data/metadata-output}"
curl -s -X POST http://localhost:9090/introspect \
  -H "Content-Type: application/json" \
  -d '{"connection_uri":"'"$CONNECTION_URI"'","output_dir":"'"$OUTPUT_DIR"'","generate_metadata":true,"include_tables":[],"mutations_version":"v2"}' \
  > /tmp/introspect_result.json

if jq -e ".success == true" /tmp/introspect_result.json > /dev/null 2>&1; then
  TABLES_COUNT=$(jq -r ".tables_count // 0" /tmp/introspect_result.json)
  echo "✅ Introspection complete: $TABLES_COUNT tables"
else
  echo "❌ Introspection failed"
  cat /tmp/introspect_result.json
fi

# Keep engine running
wait $ENGINE_PID
