# Connector Dependencies

This directory contains external connector dependencies used by the Hasura v3 engine.

## Contents

### ndc-postgres-3.1.0-upgraded

NDC (Native Data Connector) for PostgreSQL, version 3.1.0 with modifications for Rust edition 2024 compatibility.

**Modifications from upstream:**
- Updated workspace edition from 2021 to 2024
- Fixed `gen` keyword conflicts (now a reserved keyword in Rust 2024) by using raw identifier `r#gen`
- Removed unnecessary `ref` binding modifiers in pattern matching per edition 2024 rules
- Fixed move semantics issues with `as_ref()` calls

**Why vendored here:**
- Allows us to use Rust edition 2024 features in the main workspace
- Provides immediate control over compatibility fixes
- Temporary solution until upstream officially supports edition 2024

**Updating:**
When upstream ndc-postgres releases a version with edition 2024 support:
1. Replace this directory with the new version
2. Update path in workspace `Cargo.toml` [workspace.dependencies]
3. Or switch to git dependency: `ndc-postgres-configuration = { git = "...", tag = "vX.X.X" }`

### opendd-generator

OpenDD (Open Data Domain) metadata generator utilities.

## Development Notes

- All connector dependencies are centralized in the workspace `Cargo.toml`
- Use `{ workspace = true }` in crate dependencies instead of direct paths
- Build artifacts (`target/`) are gitignored
- Do not commit local changes to these connectors without documenting them here

## Related Files

- `/Cargo.toml` - Workspace dependencies definition
- `/crates/data-connector-layer/` - Primary consumer of these connectors
- `/crates/engine/` - Uses configuration and metadata connectors
