#!/bin/bash

# Hasura Engine Deployment Start Script
# This script sets up and starts the Hasura engine with auto-introspection

set -e

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

BLUE='\033[0;34m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
RED='\033[0;31m'
NC='\033[0m'

echo -e "${BLUE}════════════════════════════════════════════════════════════${NC}"
echo -e "${BLUE}🚀 Hasura Engine Deployment${NC}"
echo -e "${BLUE}════════════════════════════════════════════════════════════${NC}"
echo ""

# Check if .env exists
if [ ! -f ".env" ]; then
    echo -e "${YELLOW}📝 .env file not found, creating from .env.example...${NC}"
    cp .env.example .env
    echo -e "${YELLOW}⚠️  Please update .env with your database credentials${NC}"
    echo ""
fi

# Create data directories
echo -e "${YELLOW}📁 Creating data directories...${NC}"
mkdir -p data/metadata-output data/queries
echo -e "${GREEN}✓ Directories created${NC}"
echo ""

# Create empty metadata file if not exists
if [ ! -f "data/metadata.json" ]; then
    echo -e "${YELLOW}📄 Creating empty metadata.json...${NC}"
    cat > data/metadata.json << 'EOF'
{
  "version": 3,
  "subgraphs": []
}
EOF
    echo -e "${GREEN}✓ metadata.json created${NC}"
    echo ""
fi

# Start docker compose
echo -e "${YELLOW}🐳 Starting Docker Compose...${NC}"
docker compose up -d

echo ""
echo -e "${YELLOW}⏳ Waiting for engine to be ready...${NC}"
sleep 3

# Check health
ENGINE_PORT=$(grep "ENGINE_PORT" .env | cut -d'=' -f2 | tr -d ' ' || echo "9090")
if curl -s http://localhost:$ENGINE_PORT/health > /dev/null 2>&1; then
    echo -e "${GREEN}✓ Engine is ready${NC}"
else
    echo -e "${RED}✗ Engine health check failed${NC}"
    echo -e "${YELLOW}View logs: docker compose logs -f${NC}"
    exit 1
fi

echo ""
echo -e "${GREEN}════════════════════════════════════════════════════════════${NC}"
echo -e "${GREEN}✅ HASURA ENGINE STARTED SUCCESSFULLY${NC}"
echo -e "${GREEN}════════════════════════════════════════════════════════════${NC}"
echo ""
echo "GraphQL Endpoint: http://localhost:$ENGINE_PORT/graphql"
echo "Health Check:     http://localhost:$ENGINE_PORT/health"
echo ""
echo -e "${YELLOW}Useful commands:${NC}"
echo "  View logs:      docker compose logs -f engine"
echo "  Stop:           docker compose down"
echo "  Stop (remove volumes): docker compose down -v"
echo ""
