#!/bin/bash

# Stop Hasura Engine Deployment

set -e

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

YELLOW='\033[1;33m'
GREEN='\033[0;32m'
NC='\033[0m'

echo -e "${YELLOW}🛑 Stopping Hasura Engine...${NC}"
docker compose down

echo -e "${GREEN}✅ Hasura Engine stopped${NC}"
