.PHONY: help build clean dev-query dev-mutation-insert dev-mutation-update dev-mutation-delete dev-subscription dev-relationships test-all github-build docker-up-with-introspect docker-down docker-logs docker-restart

# Load .env file if it exists
-include .env
export

# Colors for output
BLUE := \033[0;34m
GREEN := \033[0;32m
YELLOW := \033[1;33m
RED := \033[0;31m
NC := \033[0m # No Color

# GitHub Container Registry configuration
GHCR_REGISTRY := ghcr.io
GITHUB_OWNER ?= binhth-rust
IMAGE_NAME := bbf-hasura-engine
IMAGE_TAG := latest
GHCR_IMAGE := $(GHCR_REGISTRY)/$(GITHUB_OWNER)/$(IMAGE_NAME):$(IMAGE_TAG)

# Configuration - override these with environment variables or .env file
# Priority: command-line > .env file > defaults
# Example: POSTGRES_HOST=your-host make dev-query
POSTGRES_HOST ?= localhost
POSTGRES_PORT ?= 5432
POSTGRES_DB ?= $(POSTGRES_DATABASE)
ifeq ($(POSTGRES_DB),)
POSTGRES_DB := postgres
endif
POSTGRES_USER ?= postgres
POSTGRES_PASSWORD ?= password
POSTGRES_URI := postgresql://$(POSTGRES_USER):$(POSTGRES_PASSWORD)@$(POSTGRES_HOST):$(POSTGRES_PORT)/$(POSTGRES_DB)

ENGINE_PORT ?= 3007
GRAPHQL_PORT ?= 9090
OUTPUT_DIR := ./static/postgres
METADATA_PATH := $(OUTPUT_DIR)/metadata.json

# Build engine
build:
	@echo "$(BLUE)════════════════════════════════════════════════════════════$(NC)"
	@echo "$(BLUE)🔨 Building Engine$(NC)"
	@echo "$(BLUE)════════════════════════════════════════════════════════════$(NC)"
	@cargo build --release --bin engine
	@echo ""
	@echo "$(GREEN)✅ Build complete: target/release/engine$(NC)"

# Build and push Docker image to GitHub Container Registry
github-build:
	@echo "$(BLUE)════════════════════════════════════════════════════════════$(NC)"
	@echo "$(BLUE)🔨 Building and pushing Docker image to $(GHCR_IMAGE)...$(NC)"
	@echo "$(BLUE)════════════════════════════════════════════════════════════$(NC)"
	@docker build -t $(GHCR_IMAGE) .
	@docker push $(GHCR_IMAGE)
	@echo ""
	@echo "$(GREEN)✅ Successfully pushed to $(GHCR_IMAGE)$(NC)"

# Clean all
clean:
	@echo "$(YELLOW)🧹 Cleaning...$(NC)"
	@cargo clean
	@rm -rf $(OUTPUT_DIR)
	@pkill -9 engine 2>/dev/null || true
	@rm -f /tmp/engine*.log
	@echo "$(GREEN)✅ Clean complete$(NC)"

.DEFAULT_GOAL := help
# ═══════════════════════════════════════════════════════════
# In-Memory Mode: Start engine → introspect → use cache
# ═══════════════════════════════════════════════════════════
dev-inmemory:
	@echo "$(BLUE)════════════════════════════════════════════════════════════$(NC)"
	@echo "$(BLUE)🚀 In-Memory Metadata Mode$(NC)"
	@echo "$(BLUE)════════════════════════════════════════════════════════════$(NC)"
	@echo ""
	@echo "$(YELLOW)Step 0: Killing old engines...$(NC)"
	@pkill -9 engine 2>/dev/null || true
	@sleep 1
	@echo "  $(GREEN)✓ Clean slate$(NC)"
	@echo ""
	@echo "$(YELLOW)Step 1: Building engine...$(NC)"
	@cargo build --release --bin engine 2>&1 | tail -5
	@echo ""
	@sh -c 'RED="\033[0;31m"; GREEN="\033[0;32m"; YELLOW="\033[1;33m"; BLUE="\033[0;34m"; NC="\033[0m"; \
		echo ""; \
		echo "$${YELLOW}Step 2: Starting engine (direct NDC mode)...$${NC}"; \
		mkdir -p $(OUTPUT_DIR); \
		CONNECTION_URI=$(POSTGRES_URI) RUST_LOG=info,data_connector_layer=debug ./target/release/engine \
			--metadata-path ./static/empty-metadata.json \
			--host 0.0.0.0 \
			--port $(GRAPHQL_PORT) \
			--otlp-endpoint http://localhost:4317 \
			--expose-internal-errors \
			--enable-direct-ndc > /tmp/engine_inmemory.log 2>&1 & \
		ENGINE_PID=$$!; \
		echo "  Engine PID: $$ENGINE_PID"; \
		sleep 3; \
		if ! curl -s http://localhost:$(GRAPHQL_PORT)/health > /dev/null 2>&1; then \
			echo "$${RED}❌ Engine failed to start$${NC}"; \
			tail -20 /tmp/engine_inmemory.log; \
			exit 1; \
		fi; \
		echo "  $${GREEN}✓ Engine ready (blank state)$${NC}"; \
		echo ""; \
		echo "$${YELLOW}Step 3: Introspecting database (hot-reload to memory)...$${NC}"; \
		curl -s -X POST http://localhost:$(GRAPHQL_PORT)/introspect \
			-H "Content-Type: application/json" \
			-d "{\"connection_uri\":\"$(POSTGRES_URI)\",\"output_dir\":\"$(OUTPUT_DIR)\",\"generate_metadata\":true,\"include_tables\":[],\"mutations_version\":\"v2\"}" \
			> /tmp/introspect_result.json; \
		if ! jq -e ".success == true" /tmp/introspect_result.json > /dev/null 2>&1; then \
			echo "$${RED}❌ Introspection failed$${NC}"; \
			cat /tmp/introspect_result.json; \
			echo ""; \
			echo "$${YELLOW}Last 100 lines from engine log:$${NC}"; \
			tail -100 /tmp/engine_inmemory.log; \
			kill $$ENGINE_PID 2>/dev/null || true; \
			exit 1; \
		fi; \
		TABLES_COUNT=$$(jq -r ".tables_count // 0" /tmp/introspect_result.json); \
		echo "  $${GREEN}✓ Introspection complete: $$TABLES_COUNT tables$${NC}"; \
		echo "  $${GREEN}✓ Metadata cached in-memory$${NC}"; \
		echo ""; \
		echo "$${YELLOW}Step 4: Testing GraphQL...$${NC}"; \
		QUERIES_COUNT=$$(curl -s http://localhost:$(GRAPHQL_PORT)/graphql \
			-H "Content-Type: application/json" \
			-d "{\"query\":\"{ __type(name: \\\"Query\\\") { fields { name } } }\"}" \
			| jq -r ".data.__type.fields | length // 0"); \
		echo "  $${GREEN}✓ GraphQL API ready$${NC}"; \
		echo "  $${GREEN}✓ Available queries: $$QUERIES_COUNT$${NC}"; \
		echo ""; \
		echo "$${YELLOW}Step 5: Introspecting Native Queries (SQL files)...$${NC}"; \
		NQ_RESULT=$$(curl -s -X POST http://localhost:$(GRAPHQL_PORT)/introspect-native-queries \
			-H "Content-Type: application/json" \
			-d "{\"base_directory\": \"./queries\"}"); \
		NQ_SUCCESS=$$(echo "$$NQ_RESULT" | jq -r ".success // false"); \
		if [ "$$NQ_SUCCESS" = "true" ]; then \
			NQ_DB=$$(echo "$$NQ_RESULT" | jq -r ".detected_database"); \
			NQ_SCANNED=$$(echo "$$NQ_RESULT" | jq -r ".scanned"); \
			NQ_PROCESSED=$$(echo "$$NQ_RESULT" | jq -r ".processed"); \
			NQ_FAILED=$$(echo "$$NQ_RESULT" | jq -r ".failed"); \
			echo "  $${GREEN}✓ Native query introspection complete$${NC}"; \
			echo "  $${GREEN}✓ Database: $$NQ_DB$${NC}"; \
			echo "  $${GREEN}✓ Scanned: $$NQ_SCANNED files$${NC}"; \
			echo "  $${GREEN}✓ Processed: $$NQ_PROCESSED, Failed: $$NQ_FAILED$${NC}"; \
		else \
			echo "$${RED}❌ Native query introspection failed$${NC}"; \
		fi; \
		echo ""; \
		echo "$${GREEN}════════════════════════════════════════════════════════════$${NC}"; \
		echo "$${GREEN}✅ ENGINE RUNNING (In-Memory Metadata)$${NC}"; \
		echo "$${GREEN}════════════════════════════════════════════════════════════$${NC}"; \
		echo ""; \
		echo "Summary:"; \
		echo "  • Engine PID: $$ENGINE_PID"; \
		echo "  • GraphQL endpoint: http://localhost:$(GRAPHQL_PORT)/graphql"; \
		echo "  • Metadata: IN-MEMORY (from /introspect hot-reload)"; \
		echo "  • Tables introspected: $$TABLES_COUNT"; \
		echo "  • GraphQL queries: $$QUERIES_COUNT"; \
		echo "  • Native queries: $$NQ_PROCESSED processed, $$NQ_FAILED failed"; \
		echo ""; \
		echo "$${YELLOW}Notes:$${NC}"; \
		echo "  • Metadata is stored IN-MEMORY only"; \
		echo "  • Files in $(OUTPUT_DIR)/ are just artifacts"; \
		echo "  • Engine uses MetadataCache (not files)"; \
		echo ""; \
		echo "$${YELLOW}To stop: pkill engine$${NC}"; \
		echo "$${YELLOW}View logs: tail -f /tmp/engine_inmemory.log$${NC}"; \
		echo ""; \
		wait $$ENGINE_PID || true \
	'


# ═══════════════════════════════════════════════════════════
# Docker Compose with Auto-Introspection
# ═══════════════════════════════════════════════════════════

# Start Docker Compose and automatically run introspection
docker-up-with-introspect:
	@echo "$(BLUE)════════════════════════════════════════════════════════════$(NC)"
	@echo "$(BLUE)🐳 Starting Docker Compose with auto-introspection${NC}"
	@echo "$(BLUE)════════════════════════════════════════════════════════════$(NC)"
	@echo ""
	@echo "$(YELLOW)Step 1: Starting Docker Compose...$(NC)"
	@docker compose up -d
	@echo "  $(GREEN)✓ Docker Compose started${NC}"
	@echo ""
	@echo "$(YELLOW)Step 2: Waiting for engine to be ready...$(NC)"
	@for i in 1 2 3 4 5 6 7 8 9 10; do \
		if curl -s http://localhost:$(GRAPHQL_PORT)/health > /dev/null 2>&1; then \
			echo "  $(GREEN)✓ Engine is ready${NC}"; \
			break; \
		fi; \
		echo "  Attempt $$i/10..."; \
		sleep 1; \
	done
	@echo ""
	@echo "$(YELLOW)Step 3: Running database introspection...$(NC)"
	@./introspect-database.sh "$(POSTGRES_URI)" "$(OUTPUT_DIR)" "$(GRAPHQL_PORT)" || echo "$(YELLOW)Note: Database introspection optional$(NC)"
	@echo ""
	@echo "$(YELLOW)Step 4: Running native query introspection...$(NC)"
	@./introspect-native-queries.sh "./queries" "$(GRAPHQL_PORT)" || echo "$(YELLOW)Note: Native queries optional$(NC)"
	@echo ""
	@echo "$(GREEN)════════════════════════════════════════════════════════════$(NC)"
	@echo "$(GREEN)✅ ENGINE READY WITH METADATA${NC}"
	@echo "$(GREEN)════════════════════════════════════════════════════════════$(NC)"
	@echo ""
	@echo "Summary:"
	@echo "  • GraphQL endpoint: http://localhost:$(GRAPHQL_PORT)/graphql"
	@echo "  • Database: $(POSTGRES_DB)"
	@echo "  • Connection: $(POSTGRES_HOST):$(POSTGRES_PORT)"
	@echo "  • Metadata output: $(OUTPUT_DIR)/metadata.json"
	@echo ""
	@echo "$(YELLOW)View logs: docker compose logs -f$(NC)"
	@echo "$(YELLOW)Stop: docker compose down$(NC)"

# Stop Docker Compose
docker-down:
	@echo "$(YELLOW)🛑 Stopping Docker Compose...$(NC)"
	@docker compose down
	@echo "$(GREEN)✅ Docker Compose stopped$(NC)"

# View Docker Compose logs
docker-logs:
	@docker compose logs -f engine

# Restart Docker Compose with introspection
docker-restart:
	@echo "$(YELLOW)🔄 Restarting Docker Compose...$(NC)"
	@docker compose down
	@make docker-up-with-introspect
