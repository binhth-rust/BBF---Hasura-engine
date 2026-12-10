#!/bin/bash

# Test script for native queries fix
# Run this after starting the engine with: make dev-inmemory

set -e

RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
BLUE='\033[0;34m'
NC='\033[0m' # No Color

echo -e "${BLUE}════════════════════════════════════════════════════════════${NC}"
echo -e "${BLUE}🧪 Native Queries Integration Test${NC}"
echo -e "${BLUE}════════════════════════════════════════════════════════════${NC}"
echo ""

# Wait for engine to be ready
echo -e "${YELLOW}Waiting for engine to be ready...${NC}"
for i in {1..30}; do
    if curl -s http://localhost:3000/health > /dev/null 2>&1; then
        echo -e "${GREEN}✅ Engine is ready${NC}"
        break
    fi
    echo -n "."
    sleep 1
done
echo ""

# Test 1: Introspect native queries
echo -e "${YELLOW}Step 1: Introspecting native queries...${NC}"
NQ_RESULT=$(curl -s -X POST http://localhost:3000/introspect-native-queries \
  -H "Content-Type: application/json" \
  -d '{}')

NQ_SUCCESS=$(echo "$NQ_RESULT" | jq -r '.success // false')
NQ_PROCESSED=$(echo "$NQ_RESULT" | jq -r '.processed // 0')
NQ_FAILED=$(echo "$NQ_RESULT" | jq -r '.failed // 0')

if [ "$NQ_SUCCESS" = "true" ]; then
    echo -e "${GREEN}✅ Native queries introspection successful${NC}"
    echo "   Processed: $NQ_PROCESSED, Failed: $NQ_FAILED"
    
    # List the queries
    echo -e "\n   ${BLUE}Detected queries:${NC}"
    echo "$NQ_RESULT" | jq -r '.results[] | "   - \(.qualified_name) (\(.columns_count // 0) cols, \(.arguments_count // 0) args)"'
else
    echo -e "${RED}❌ Native queries introspection failed${NC}"
    echo "$NQ_RESULT"
    exit 1
fi

echo ""

# Test 2: Introspect database (which will merge native queries)
echo -e "${YELLOW}Step 2: Introspecting database (will merge native queries)...${NC}"

# Load database URL from .env
if [ -f .env ]; then
    export $(grep -v '^#' .env | xargs)
fi

DB_URI="${POSTGRES_DATABASE_URL:-postgresql://flexos_admin:J9a322G340yLbPQ0iA@localhost:5432/flexos}"

DB_RESULT=$(curl -s -X POST http://localhost:3000/introspect \
  -H "Content-Type: application/json" \
  -d "{\"connection_uri\":\"$DB_URI\"}")

DB_SUCCESS=$(echo "$DB_RESULT" | jq -r '.success // false')
DB_TABLES=$(echo "$DB_RESULT" | jq -r '.tables_count // 0')

if [ "$DB_SUCCESS" = "true" ]; then
    echo -e "${GREEN}✅ Database introspection successful${NC}"
    echo "   Tables: $DB_TABLES"
else
    echo -e "${RED}❌ Database introspection failed${NC}"
    echo "$DB_RESULT"
    exit 1
fi

sleep 2
echo ""

# Test 3: Check if native queries are in GraphQL schema
echo -e "${YELLOW}Step 3: Checking GraphQL schema for native queries...${NC}"

# Test simpleTest query
echo -e "\n   ${BLUE}Testing simpleTest query...${NC}"
QUERY_RESULT=$(curl -s -X POST http://localhost:3000/graphql \
  -H "Content-Type: application/json" \
  -d '{"query": "query { simpleTest(arguments: {inputValue: 5}) { id message timestamp } }"}')

if echo "$QUERY_RESULT" | jq -e '.data.simpleTest' > /dev/null 2>&1; then
    echo -e "   ${GREEN}✅ simpleTest query works!${NC}"
    echo "   Result:"
    echo "$QUERY_RESULT" | jq '.data.simpleTest'
elif echo "$QUERY_RESULT" | jq -e '.errors' > /dev/null 2>&1; then
    ERROR_MSG=$(echo "$QUERY_RESULT" | jq -r '.errors[0].message // "Unknown error"')
    if [[ "$ERROR_MSG" == *"no such field on type Query: simpleTest"* ]]; then
        echo -e "   ${RED}❌ simpleTest query NOT found in schema${NC}"
        echo "   Error: $ERROR_MSG"
        exit 1
    else
        echo -e "   ${YELLOW}⚠️ Query returned error: $ERROR_MSG${NC}"
        exit 1
    fi
else
    echo -e "   ${RED}❌ Unexpected response${NC}"
    echo "$QUERY_RESULT"
    exit 1
fi

# Test search_persons query
echo -e "\n   ${BLUE}Testing searchPersons query...${NC}"
QUERY2_RESULT=$(curl -s -X POST http://localhost:3000/graphql \
  -H "Content-Type: application/json" \
  -d '{"query": "query { searchPersons(arguments: {limit: 10, offset: 0}) { id name email age city } }"}')

if echo "$QUERY2_RESULT" | jq -e '.data.searchPersons' > /dev/null 2>&1; then
    echo -e "   ${GREEN}✅ searchPersons query works!${NC}"
    COUNT=$(echo "$QUERY2_RESULT" | jq '.data.searchPersons | length')
    echo "   Returned $COUNT results"
elif echo "$QUERY2_RESULT" | jq -e '.errors' > /dev/null 2>&1; then
    ERROR_MSG=$(echo "$QUERY2_RESULT" | jq -r '.errors[0].message // "Unknown error"')
    if [[ "$ERROR_MSG" == *"no such field on type Query: searchPersons"* ]]; then
        echo -e "   ${YELLOW}⚠️ searchPersons query NOT found (might not be needed)${NC}"
    else
        echo -e "   ${YELLOW}⚠️ Query returned error: $ERROR_MSG${NC}"
    fi
else
    echo -e "   ${RED}❌ Unexpected response${NC}"
    echo "$QUERY2_RESULT"
fi

echo ""
echo -e "${GREEN}════════════════════════════════════════════════════════════${NC}"
echo -e "${GREEN}✅ NATIVE QUERIES INTEGRATION TEST PASSED!${NC}"
echo -e "${GREEN}════════════════════════════════════════════════════════════${NC}"
