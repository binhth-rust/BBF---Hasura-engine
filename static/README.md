# Static Assets & Metadata

This directory contains OpenDD metadata and configuration files for the v3-engine.

## Structure

```
static/
├── auth/                    # Authentication webhook configurations
├── postgres/                # PostgreSQL connector configuration
├── production/              # Production metadata (if applicable)
├── metadata.json            # Main OpenDD metadata file
├── empty-metadata.json      # Minimal metadata template
└── .gitignore              # Ignores generated/temporary outputs
```

## Generated Directories (Not in Git)

These directories are created at runtime by `make dev-full` or `make introspect`:

- `metadata_output/` - Default output from introspection
- `*_output/`, `*_test/`, etc. - Temporary introspection outputs

## Usage

### Use existing metadata
```bash
make dev
# Uses ./static/metadata.json by default
```

### Generate fresh metadata from database
```bash
make dev-full
# Introspects database and generates metadata in ./static/metadata_output/
```

### Introspect specific tables
```bash
make introspect INCLUDE_TABLES='users,orders' OUTPUT_DIR=./static/my_output
make dev METADATA_PATH=./static/my_output/metadata.json
```

## Files

### metadata.json
Main OpenDD metadata file with DataConnectorLink, Models, Permissions, etc.

### empty-metadata.json
Minimal metadata template for testing or as a starting point.

### postgres/
PostgreSQL connector configuration (ndc-postgres v4 format).

### auth/
Authentication webhook configurations for testing.
