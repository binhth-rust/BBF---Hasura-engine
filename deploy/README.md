# Hasura Engine Deployment

Self-contained deployment package for Hasura Engine with Docker Compose.

## Quick Start

### 1. First Time Setup

```bash
# Copy and configure environment variables
cp .env.example .env

# Edit .env with your database credentials
nano .env
```

### 2. Start the Engine

```bash
# Run the start script (creates data directories, starts docker compose)
chmod +x start.sh stop.sh
./start.sh
```

Or use docker-compose directly:
```bash
docker compose up -d
```

### 3. Access GraphQL

- GraphQL Endpoint: `http://localhost:9090/graphql`
- Health Check: `http://localhost:9090/health`

## Configuration

### Environment Variables (.env)

Create `.env` from `.env.example` and update:

```env
# Engine Port
ENGINE_PORT=9090
PORT=9090

# PostgreSQL Connection
POSTGRES_HOST=your-db-host
POSTGRES_PORT=5432
POSTGRES_DATABASE=your-database
POSTGRES_USER=your-user
POSTGRES_PASSWORD=your-password

# Metadata Output
POSTGRES_METADATA_PATH=./data/metadata-output

# Logging
RUST_LOG=info
```

## Directory Structure

```
deploy/
├── docker-compose.yaml      # Docker Compose configuration
├── .env.example             # Environment variables template
├── .env                      # (created) Your environment variables
├── start.sh                 # Start script
├── stop.sh                  # Stop script
├── README.md                # This file
└── data/
    ├── metadata.json        # (created) Metadata file
    ├── metadata-output/     # (created) Introspection output
    └── queries/             # (created) SQL queries directory
```

## Common Commands

### Start
```bash
./start.sh
```

### Stop
```bash
./stop.sh
```

### View Logs
```bash
docker compose logs -f engine
```

### Stop and Remove Volumes
```bash
docker compose down -v
```

### Rebuild Image
```bash
docker compose pull  # Pull latest image
docker compose up -d --force-recreate  # Recreate containers
```

## Database Introspection

The engine automatically introspects your database on startup:

1. Connects to PostgreSQL using `POSTGRES_*` environment variables
2. Discovers tables and relationships
3. Generates metadata in `./data/metadata-output/metadata.json`
4. Loads metadata into GraphQL schema

To manually trigger introspection:

```bash
curl -X POST http://localhost:9090/introspect \
  -H "Content-Type: application/json" \
  -d '{
    "connection_uri": "postgresql://user:pass@host:5432/db",
    "output_dir": "./data/metadata-output",
    "generate_metadata": true,
    "include_tables": [],
    "mutations_version": "v2"
  }'
```

## Troubleshooting

### Engine won't start
```bash
docker compose logs -f engine
```

### Database connection failed
- Check `POSTGRES_HOST`, `POSTGRES_PORT`, `POSTGRES_USER`, `POSTGRES_PASSWORD`
- Verify database is accessible: `psql -h $POSTGRES_HOST -U $POSTGRES_USER -d $POSTGRES_DATABASE`

### Port already in use
- Change `ENGINE_PORT` in `.env`
- Or stop the existing process: `lsof -i :9090`

## Production Considerations

- Use strong passwords in `.env`
- Keep `.env` out of version control
- Use environment-specific `.env` files for different deployments
- Consider using secrets management (Kubernetes Secrets, AWS Secrets Manager, etc.)
- Mount persistent volumes for metadata and queries
- Enable HTTPS/TLS in production

## Support

For issues or questions about the Hasura Engine, see:
- Documentation: Check the main repository
- Issues: Report bugs and request features

---

Generated for BBF Hasura Engine Deployment
