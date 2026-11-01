#!/bin/bash

set -e

echo "🔨 Building OpenDD Introspect Server..."

cd "$(dirname "$0")"

# Build the server
cargo build --release --bin introspect-server

echo "✅ Build complete!"
echo ""
echo "🚀 Starting server..."
echo ""

# Set default environment variables if not set
export PORT="${PORT:-3007}"
export HASURA_ENDPOINT="${HASURA_ENDPOINT:-http://localhost:3000}"
export RUST_LOG="${RUST_LOG:-info}"

echo "📍 Configuration:"
echo "   Port: $PORT"
echo "   Hasura Endpoint: $HASURA_ENDPOINT"
echo "   Log Level: $RUST_LOG"
echo ""

# Run the server
./target/release/introspect-server
