#!/bin/bash
set -e

echo "🧹 Clearing idle connections..."
psql postgresql://flexos_admin:J9a322G340yLbPQ0iA@10.3.16.86:5432/flexos -c "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE state='idle' AND datname='flexos' AND pid != pg_backend_pid()" > /dev/null

echo "🛑 Stopping Docker..."
docker compose down

echo "🚀 Starting Docker..."
docker compose up -d

echo "⏳ Waiting for engine (60s)..."
sleep 60

echo "✅ Health check..."
curl -s http://localhost:9099/health || echo "Health check failed"

echo ""
echo "🔥 Running stress test..."
cd /home/binhth/Documents/github/bff
./bombardier -c 100 -d 10s -l -m POST -H "Content-Type: application/json" -b '{"query":"query MyQuery {\n  flexcoreFlexEnumOptionsById(id: \"9\") {\n    id\n  }\n}","operationName":"MyQuery"}' http://localhost:9099/graphql

echo ""
echo "📊 Pool status:"
psql postgresql://flexos_admin:J9a322G340yLbPQ0iA@10.3.16.86:5432/flexos -c "SELECT count(*) as idle FROM pg_stat_activity WHERE state='idle' AND datname='flexos'"
