#!/bin/bash

# Test script for native query field mapping fix
# This script verifies that camelCase GraphQL fields correctly map to snake_case database columns

set -e

BLUE='\033[0;34m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
RED='\033[0;31m'
NC='\033[0m'

echo -e "${BLUE}════════════════════════════════════════════════════════════${NC}"
echo -e "${BLUE}Native Query Field Mapping Test${NC}"
echo -e "${BLUE}════════════════════════════════════════════════════════════${NC}"
echo ""

# Check if engine is running
if ! curl -s http://localhost:3000/health > /dev/null 2>&1; then
    echo -e "${RED}❌ Engine is not running on port 3000${NC}"
    echo "Please start the engine first:"
    echo "  CONNECTION_URI=\"postgresql://postgres:password@localhost:5432/postgres\" ./target/release/engine --metadata-path ./static/metadata_generated/metadata.json --port 3000 --enable-direct-ndc --expose-internal-errors"
    exit 1
fi

echo -e "${GREEN}✓ Engine is running${NC}"
echo ""

echo -e "${YELLOW}Test 1: Introspect native queries...${NC}"
INTROSPECT_RESULT=$(curl -s -X POST http://localhost:3000/introspect-native-queries \
    -H "Content-Type: application/json" \
    -d '{"config_dir":"./connector/ndc-postgres","connection_uri":"postgresql://postgres:password@localhost:5432/postgres"}')

if echo "$INTROSPECT_RESULT" | jq -e '.success == true' > /dev/null 2>&1; then
    NQ_COUNT=$(echo "$INTROSPECT_RESULT" | jq -r '.native_queries_count // 0')
    echo -e "  ${GREEN}✓ Introspection successful: $NQ_COUNT native queries detected${NC}"
else
    echo -e "  ${RED}❌ Introspection failed${NC}"
    echo "$INTROSPECT_RESULT" | jq .
    exit 1
fi

echo ""
echo -e "${YELLOW}Test 2: Query native query with camelCase fields...${NC}"

# Test query: persons_search_persons with camelCase fields
QUERY='{ personsSearchPersons(args: {custodianId: "1", limit: "1"}) { createdAt createdBy custodianId dataStatus } }'

echo "  Query: $QUERY"
echo ""

RESULT=$(curl -s -X POST http://localhost:3000/graphql \
    -H "Content-Type: application/json" \
    -H "x-hasura-role: admin" \
    -d "{\"query\":\"$QUERY\"}")

echo "  Response:"
echo "$RESULT" | jq .

if echo "$RESULT" | jq -e '.errors' > /dev/null 2>&1; then
    ERROR_MSG=$(echo "$RESULT" | jq -r '.errors[0].message')
    if echo "$ERROR_MSG" | grep -q "Column.*not found"; then
        echo ""
        echo -e "${RED}❌ TEST FAILED: Column not found error${NC}"
        echo -e "${RED}The field mapping is not working correctly${NC}"
        exit 1
    elif echo "$ERROR_MSG" | grep -q "validation failed"; then
        echo ""
        echo -e "${YELLOW}⚠ Field not in schema (need to re-introspect metadata)${NC}"
        exit 1
    else
        echo ""
        echo -e "${RED}❌ TEST FAILED: ${ERROR_MSG}${NC}"
        exit 1
    fi
fi

if echo "$RESULT" | jq -e '.data.personsSearchPersons' > /dev/null 2>&1; then
    echo ""
    echo -e "${GREEN}✅ TEST PASSED: Query executed successfully${NC}"
    echo ""
    echo "Returned fields:"
    echo "$RESULT" | jq -r '.data.personsSearchPersons[0] | to_entries[] | "  • \(.key): \(.value)"'
else
    echo ""
    echo -e "${RED}❌ TEST FAILED: No data returned${NC}"
    exit 1
fi

echo ""
echo -e "${GREEN}════════════════════════════════════════════════════════════${NC}"
echo -e "${GREEN}✅ ALL TESTS PASSED${NC}"
echo -e "${GREEN}════════════════════════════════════════════════════════════${NC}"
echo ""
echo "The fix is working correctly:"
echo "  • camelCase GraphQL fields → snake_case database columns"
echo "  • Native query field mapping is functional"
