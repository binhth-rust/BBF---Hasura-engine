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

echo "⏳ Waiting for engine to start (may take longer in direct NDC mode)..."

# Wait for health check with longer timeout for direct mode
MAX_ATTEMPTS=60
ATTEMPT=0
while [ $ATTEMPT -lt $MAX_ATTEMPTS ]; do
  if curl -s http://localhost:9090/health > /dev/null 2>&1; then
    echo "✅ Engine is ready"
    break
  fi
  ATTEMPT=$((ATTEMPT + 1))
  if [ $ATTEMPT -eq $MAX_ATTEMPTS ]; then
    echo "❌ Engine failed to start after $MAX_ATTEMPTS attempts (60 seconds)"
    echo "Last engine logs:"
    ps aux | grep engine
    exit 1
  fi
  if [ $((ATTEMPT % 10)) -eq 0 ]; then
    echo "  Still waiting... ($ATTEMPT/$MAX_ATTEMPTS)"
  fi
  sleep 1
done

# Run introspection if CONNECTION_URI is set
if [ -n "$CONNECTION_URI" ]; then
  echo "🔍 Running introspection..."
  OUTPUT_DIR="${POSTGRES_METADATA_PATH:-/app/data/metadata-output}"
  mkdir -p "$OUTPUT_DIR"
  
  curl -s -X POST http://localhost:9090/introspect \
    -H "Content-Type: application/json" \
    -d '{"connection_uri":"'"$CONNECTION_URI"'","output_dir":"'"$OUTPUT_DIR"'","generate_metadata":true,"include_tables":[],"mutations_version":"v2"}' \
    > /tmp/introspect_result.json
  
  if jq -e ".success == true" /tmp/introspect_result.json > /dev/null 2>&1; then
    TABLES_COUNT=$(jq -r ".tables_count // 0" /tmp/introspect_result.json)
    echo "✅ Introspection complete: $TABLES_COUNT tables"
  else
    echo "⚠️  Introspection response:"
    cat /tmp/introspect_result.json
  fi
else
  echo "⚠️  CONNECTION_URI not set, skipping introspection"
fi

# Run native queries introspection if queries directory exists
if [ -d "/app/queries" ]; then
  echo "🔍 Running native queries introspection..."
  NQ_RESULT=$(curl -s -X POST http://localhost:9090/introspect-native-queries \
    -H "Content-Type: application/json" \
    -d '{"base_directory": "/app/queries"}')
  
  NQ_SUCCESS=$(echo "$NQ_RESULT" | jq -r ".success // false")
  if [ "$NQ_SUCCESS" = "true" ]; then
    NQ_PROCESSED=$(echo "$NQ_RESULT" | jq -r ".processed")
    NQ_FAILED=$(echo "$NQ_RESULT" | jq -r ".failed")
    echo "✅ Native queries: $NQ_PROCESSED processed, $NQ_FAILED failed"
  else
    echo "⚠️  Native queries introspection skipped or failed"
  fi
fi

echo "✅ Engine started successfully"

# Keep engine running
wait $ENGINE_PID
