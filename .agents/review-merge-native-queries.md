# Native Query Integration in Database Introspection

Native queries are loaded from persistent cache and merged into the GraphQL schema at the right point in the hot-reload lifecycle. The implementation preserves existing native queries across database introspection cycles and integrates them into the generated OpenDD metadata.

**Watch for:** The native query cache survives database schema changes because it's restored after introspection; ensure this is the intended behavior for your use case. No test coverage exists for the native query merging during the /introspect cycle; the integration has been manually verified but isn't tested as part of CI.

**Verdict**: APPROVED

---

## High-level view

Native queries flow into the introspection pipeline at a well-chosen point: after database schema is introspected and base metadata is generated, but before schema resolution and GraphQL compilation. This placement lets new native queries discovered via the `/introspect-native-queries` endpoint be persisted to `configuration.json`, then automatically merged when the main `/introspect` endpoint runs, without requiring manual coordination.

The preserve-and-restore pattern in `introspect_database_internal` shields the native query cache from being overwritten during the introspection phase. Before the database introspector writes its config, we read and stash any existing native queries; after the write completes, we restore them back into the configuration file. This pattern is simple and effective, but means native query definitions don't go through the database-driven validation that tables do—they're trusted as-is from the cache.

The metadata patching logic, called from `introspect_and_hot_reload` at Step 2.5, uses the same `patch_metadata_with_native_queries` function that the `/introspect-native-queries` endpoint uses. This reuse ensures consistency but also means that if the patching logic changes, both hot-reload paths change together, which is a coupling point worth monitoring.

Error handling is conservative: if native query loading or patching fails, introspection continues with base metadata only. This fail-open behavior means schema will always build; the downside is that native query merging failures can be silent in the logs, potentially hiding configuration issues.

---

## Issues

<details>
<summary>Issues (4)</summary>

1. **Silent failure on patch errors** — If `patch_metadata_with_native_queries` fails at Step 2.5, the error is logged as a warning but introspection proceeds with base metadata only. A user could think their native queries are in the schema when they've actually been silently dropped due to an error.

2. **No test coverage for /introspect + native queries cycle** — The native query caching and merging is manually verified but not tested in CI. The integration between `introspect_and_hot_reload` and `patch_metadata_with_native_queries` hasn't been exercised by automated tests.

3. **Native queries bypass database validation** — Native query definitions are loaded from persistent cache without being re-validated against the database. If a database schema changes and breaks a native query, the broken query will still be merged into the schema (with potential runtime failures later).

4. **Cache consistency across restarts** — If the engine crashes between database introspection and native query reload, the native query cache remains intact but database schema could diverge. No consensus mechanism exists to detect or reconcile this state.

</details>

---

<details>
<summary>Details</summary>

### Integration Point: Step 2.5 in Correct Position

The native query loading happens at line 128 in `introspect_and_hot_reload`, after database introspection (Step 1) and base metadata generation (Step 2), but before metadata resolution (Step 3). This placement is correct: the native queries extend the generated metadata rather than being introspected from the database, so they merge in after the database artifacts are generated but in time to be included in the resolved schema.

The code reads native queries via `load_native_queries_from_config`, which parses the `/metadata/nativeQueries` section of `configuration.json`. If queries exist, they're passed to `patch_metadata_with_native_queries` (from the `introspect_native_queries_simple` module) to inject them into the OpenDD metadata objects. The patched metadata then flows through resolution and schema building.

### Configuration Reading: Preserve-and-Restore Pattern

The `introspect_database_internal` function (line 257) reads existing native queries before running the database introspector, then restores them after the introspector writes its config. The flow is:

1. `read_native_queries_from_config` (line 2430) reads the `/metadata/nativeQueries` object from `configuration.json`. If the file doesn't exist or has no native queries section, it returns an empty object without error.

2. The database introspector runs and completely overwrites `configuration.json` with its freshly introspected table metadata.

3. `restore_native_queries_to_config` (line 2451) writes the stashed native queries back into the `/metadata/nativeQueries` section of the newly written config.

This pattern ensures native queries survive database introspection, but assumes the native query cache is authoritative—no re-validation against the database happens during restore.

### Metadata Patching: Merge Point and Error Handling

At Step 2.5 (line 128), `load_native_queries_from_config` is called again to read the now-restored native queries. If any exist, they're passed to `patch_metadata_with_native_queries`. The logic here is confirmed but error handling is conservative: if the call succeeds, the patched metadata replaces the base metadata (line 141). If it fails, introspection logs a warning and continues with base metadata only (line 143).

This fail-open design ensures the schema always builds, but masks underlying problems. For example, if a native query references a table that was dropped during introspection, the patch call might fail, but the user won't see that failure clearly—they'll just find native queries missing from their schema.

### No Regressions When Native Queries Absent

When `load_native_queries_from_config` returns an empty list (the common case for databases without native queries), the patching step is skipped entirely. Database introspection and schema generation proceed unchanged. The code path has no performance penalty and no behavioral difference.

### Schema Building Integration

The merged metadata (with or without native queries) flows through the standard resolution and schema building pipeline starting at Step 3. There's no special handling for native query objects—they're treated as regular OpenDD definitions. The schema building process (line 165) returns early if any error occurs, so if the patched metadata is malformed, the error will surface at the schema-building layer, not at the patch layer.

### Persistence Across Hot-Reload

The native query cache lives in `configuration.json` at `/metadata/nativeQueries`. This is the same file that the database introspector writes to, so the preserve-and-restore cycle keeps the cache safe. However, there's a subtle race condition: if the engine process crashes between the introspection write (Step 1) and the restore (Step 1, post-introspect), the native queries are lost. This is unlikely in practice but possible.

### Coupling to patch_metadata_with_native_queries

The `patch_metadata_with_native_queries` function is called from two places:
1. `/introspect-native-queries` endpoint (hot-reload after discovery)
2. `/introspect` endpoint at Step 2.5 (hot-reload after database introspection)

This reuse ensures consistency but means changes to the patching logic affect both paths. If a bug is introduced in patching, it affects both discovery-driven and introspection-driven native query merges simultaneously.

</details>

---

## File map

<details>
<summary>Files changed</summary>

- **crates/engine/src/routes/introspect.rs** — Modified `introspect_and_hot_reload` to add Step 2.5 (lines 128–155): load native queries from config cache and merge via `patch_metadata_with_native_queries`. Added helper functions `read_native_queries_from_config` (line 2430), `restore_native_queries_to_config` (line 2451), and `load_native_queries_from_config` (line 2480) to manage the cache lifecycle across database introspection cycles.

- **crates/engine/src/routes/introspect_native_queries_simple.rs** — No changes in this review (imported and reused via `patch_metadata_with_native_queries`).

[Full diff]: Compare against base branch to see exact lines changed.

</details>
