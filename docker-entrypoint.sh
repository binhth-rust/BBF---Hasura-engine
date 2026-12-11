#!/bin/bash
set -e
if [ -f ".env" ]; then
    set -a
    source .env
    set +a
fi
BLUE='\033[0;34m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
RED='\033[0;31m'
NC='\033[0m'
echo -e "${BLUE}════════════════════════════════════════════════════════════${NC}"
echo -e "${BLUE}🐳 Docker Entrypoint - Starting Engine${NC}"
echo -e "${BLUE}════════════════════════════════════════════════════════════${NC}"
GRAPHQL_PORT="${PORT:-9090}"
POSTGRES_HOST="${POSTGRES_HOST:-localhost}"
POSTGRES_PORT="${POSTGRES_PORT:-5432}"
POSTGRES_USER="${POSTGRES_USER:-postgres}"
POSTGRES_PASSWORD="${POSTGRES_PASSWORD:-password}"
POSTGRES_DB="${POSTGRES_DATABASE:-postgres}"
POSTGRES_URI="postgresql://${POSTGRES_USER}:${POSTGRES_PASSWORD}@${POSTGRES_HOST}:${POSTGRES_PORT}/${POSTGRES_DB}"
OUTPUT_DIR="${POSTGRES_METADATA_PATH:-./static/postgres}"
echo -e "${YELLOW}Configuration:${NC}"
echo "  • Port: $GRAPHQL_PORT"
echo "  • Database: $POSTGRES_DB"
echo "  • Host: $POSTGRES_HOST:$POSTGRES_PORT"
echo ""
echo -e "${YELLOW}Starting engine...${NC}"
/usr/local/bin/engine &
ENGINE_PID=$!
echo ""
echo -e "${YELLOW}Waiting for engine to be ready...${NC}"
MAX_ATTEMPTS=30
ATTEMPT=0
while [ $ATTEMPT -lt $MAX_ATTEMPTS ]; do
    if curl -s http://localhost:$GRAPHQL_PORT/health > /dev/null 2>&1; then
        echo -e "  ${GREEN}✓ Engine is ready${NC}"
        break
    fi
    ATTEMPT=$((ATTEMPT + 1))
    sleep 1
done
if [ $ATTEMPT -eq $MAX_ATTEMPTS ]; then
    echo -e "  ${RED}✗ Engine failed to start${NC}"
    kill $ENGINE_PID 2>/dev/null || true
    exit 1
fi
echo ""
echo -e "${YELLOW}Running database introspection...${NC}"
if curl -s -X POST http://localhost:$GRAPHQL_PORT/introspect \
    -H "Content-Type: application/json" \
    -d "{\"connection_uri\":\"$POSTGRES_URI\",\"output_dir\":\"$OUTPUT_DIR\",\"generate_metadata\":true,\"include_tables\":[],\"mutations_version\":\"v2\"}" \
    > /tmp/introspect_result.json 2>&1; then
    if jq -e ".success == true" /tmp/introspect_result.json > /dev/null 2>&1; then
        TABLES_COUNT=$(jq -r ".tables_count // 0" /tmp/introspect_result.json)
        echo -e "  ${GREEN}✓ Database introspection: $TABLES_COUNT tables${NC}"
    else
        echo -e "  ${YELLOW}⚠ Introspection skipped${NC}"
    fi
else
    echo -e "  ${YELLOW}⚠ Introspection skipped${NC}"
fi
echo ""
if [ -d "./queries" ]; then
    echo -e "${YELLOW}Running native query introspection...${NC}"
    NQ_RESULT=$(curl -s -X POST http://localhost:$GRAPHQL_PORT/introspect-native-queries \
        -H "Content-Type: application/json" \
        -d "{\"base_directory\": \"./queries\"}")
    NQ_SUCCESS=$(echo "$NQ_RESULT" | jq -r ".success // false")
    if [ "$NQ_SUCCESS" = "true" ]; then
        NQ_PROCESSED=$(echo "$NQ_RESULT" | jq -r ".processed // 0")
        echo -e "  ${GREEN}✓ Native queries: $NQ_PROCESSED processed${NC}"
    fi
    echo ""
fi
echo -e "${GREEN}════════════════════════════════════════════════════════════${NC}"
echo -e "${GREEN}✅ ENGINE READY WITH AUTO-INTROSPECTION${NC}"
echo -e "${GREEN}════════════════════════════════════════════════════════════${NC}"
echo ""
wait $ENGINE_PID
