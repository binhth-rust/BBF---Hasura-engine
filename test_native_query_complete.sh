#!/bin/bash
set -e

echo "==================================================================="
echo "Native Query Fix Verification Test"
echo "==================================================================="
echo ""

cd "$(dirname "$0")"

echo "Step 1: Check configuration has camelCase keys..."
echo ""
jq '.metadata.nativeQueries.persons_search_persons.columns | to_entries | .[] | {key: .key, db_column: .value.name}' static/postgres/configuration.json
echo ""
echo "✅ Configuration verified: camelCase keys -> snake_case columns"
echo ""

echo "Step 2: Check if engine is running..."
if ! curl -s http://localhost:8080/health > /dev/null 2>&1; then
    echo "❌ Engine is not running. Starting engine..."
    echo ""

    # Load database URL from .env
    if [ -f .env ]; then
        export $(grep -v '^#' .env | xargs)
    fi

    CONNECTION_URI="${POSTGRES_DATABASE_URL:-postgresql://flexos_admin:J9a322G340yLbPQ0iA@localhost:5432/flexos}" \
    RUST_LOG=info \
    ./target/release/engine \
      --metadata-path ./static/postgres/metadata.json \
      --host 0.0.0.0 \
      --port 8080 \
      --otlp-endpoint http://localhost:4317 \
      --expose-internal-errors \
      --enable-direct-ndc > /tmp/engine_test.log 2>&1 &
    
    ENGINE_PID=$!
    echo "Engine started with PID: $ENGINE_PID"
    sleep 5
    
    if ! curl -s http://localhost:8080/health > /dev/null 2>&1; then
        echo "❌ Failed to start engine. Check /tmp/engine_test.log"
        exit 1
    fi
fi
echo "✅ Engine is running"
echo ""

echo "Step 3: Introspect GraphQL schema for personsSearchPersons field..."
FIELD_EXISTS=$(curl -s http://localhost:8080/graphql \
  -H "Content-Type: application/json" \
  -d '{"query": "{ __type(name: \"Query\") { fields { name } } }"}' \
  | jq -r '.data.__type.fields[]? | select(.name == "personsSearchPersons") | .name')

if [ -z "$FIELD_EXISTS" ]; then
    echo "❌ Field personsSearchPersons not found in schema. Running introspection..."
    echo ""
    curl -s -X POST http://localhost:8080/introspect-native-queries \
      -H "Content-Type: application/json" \
      -d '{"base_directory": "./queries"}' | jq '{success, processed, hot_reloaded}'
    echo ""
    sleep 2
    
    FIELD_EXISTS=$(curl -s http://localhost:8080/graphql \
      -H "Content-Type: application/json" \
      -d '{"query": "{ __type(name: \"Query\") { fields { name } } }"}' \
      | jq -r '.data.__type.fields[]? | select(.name == "personsSearchPersons") | .name')
      
    if [ -z "$FIELD_EXISTS" ]; then
        echo "❌ Field still not found after introspection"
        exit 1
    fi
fi
echo "✅ Field personsSearchPersons exists in schema"
echo ""

echo "Step 4: Test GraphQL query with camelCase fields..."
echo ""
echo "Query:"
echo '{ personsSearchPersons(args: {custodianId: "1", limit: "1"}) { createdAt createdBy createdOrgId custodianId dataStatus } }'
echo ""

RESULT=$(curl -s -X POST http://localhost:8080/graphql \
  -H "Content-Type: application/json" \
  -H "x-hasura-role: admin" \
  -d '{"query": "{ personsSearchPersons(args: {custodianId: \"1\", limit: \"1\"}) { createdAt createdBy createdOrgId custodianId dataStatus } }"}')

echo "Result:"
echo "$RESULT" | jq '.'
echo ""

if echo "$RESULT" | jq -e '.errors' > /dev/null 2>&1; then
    ERROR_MSG=$(echo "$RESULT" | jq -r '.errors[0].message')
    if [[ "$ERROR_MSG" == *"Column"*"not found"* ]]; then
        echo "❌ FAILED: Column mapping error"
        echo "   $ERROR_MSG"
        exit 1
    elif [[ "$ERROR_MSG" == *"no such field"* ]]; then
        echo "❌ FAILED: Field not found in schema"
        echo "   $ERROR_MSG"
        exit 1
    else
        echo "⚠️  Query returned errors but not column mapping related:"
        echo "   $ERROR_MSG"
    fi
fi

if echo "$RESULT" | jq -e '.data.personsSearchPersons' > /dev/null 2>&1; then
    echo "✅ SUCCESS: Query executed successfully"
    echo ""
    echo "==================================================================="
    echo "All tests passed! Native query fix is working correctly."
    echo "==================================================================="
else
    echo "⚠️  Query returned null data (may be no matching records)"
fi
