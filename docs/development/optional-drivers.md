# Optional path drivers

DataZen ships a **Basic** SKU with four core drivers (`postgres`, `mysql`, `sqlite`, `redis`). Additional database engines live as **path drivers** under `crates/drivers/` and are listed in [`drivers-registry.json`](../../drivers-registry.json) at the repo root.

This document covers the four optional engines maintained as path drivers: **MongoDB**, **ClickHouse**, **DuckDB**, and **SQL Server**. Git-based drivers (Kiwi, Superset) are documented in [independent driver development](independent-driver-development.en.md).

## Inventory (2026-08-21)

| Registry id | Source | Crate | Category | In Basic SKU | In All SKU |
|-------------|--------|-------|----------|--------------|------------|
| `mongodb` | path (`crates/drivers/mongodb`) | `datazen-driver-mongodb` | document | no | yes |
| `clickhouse` | path | `datazen-driver-clickhouse` | sql | no | yes |
| `duckdb` | path | `datazen-driver-duckdb` | sql | no | yes |
| `sqlserver` | path | `datazen-driver-sqlserver` | sql | no | yes |

All four are **path drivers** (not git clones). They register at link time via `inventory` and appear in the frontend `DB_REGISTRY` only when selected at build time.

## Enabling at build / dev time

Driver selection is compile-time. Use either the CLI flag or the environment variable (env wins only when the flag is omitted):

```bash
# All path drivers (MongoDB, ClickHouse, DuckDB, SQL Server, Elasticsearch, …)
DATAZEN_DRIVERS=all pnpm tauri:dev

# Explicit subset
pnpm tauri:dev --drivers=postgres,mongodb,clickhouse,duckdb,sqlserver

# Default when omitted: basic = postgres, mysql, sqlite, redis
pnpm tauri:dev
```

Presets are resolved in [`scripts/resolve-drivers.mjs`](../../scripts/resolve-drivers.mjs):

| Preset | Registry ids |
|--------|----------------|
| `basic` (default) | `postgres`, `mysql`, `sqlite`, `redis` |
| `all` | every **path** entry in `drivers-registry.json` (excludes git drivers) |
| `stub` | empty registry (codegen smoke tests) |

Release SKUs (see [packaging.md](packaging.md) and GitHub release notes):

| SKU | Drivers |
|-----|---------|
| **Basic** | postgres, mysql, sqlite, redis |
| **All** | all path drivers (includes the four above; **excludes** Kiwi / Superset) |
| **Akulaku** | Basic + mongodb + kiwi + superset (Windows / macOS only) |

## What the Host expects (zero hardcoding)

The Host does **not** branch on `driverId === 'mongodb'` (or similar). Behavior comes from each driver's `ui/meta.ts` → generated `DB_REGISTRY` and from the Driver Command API:

| Capability | Host entry | Driver responsibility |
|------------|------------|------------------------|
| Schema browse | Connection tree, `list_objects` / `get_tables` | Implement `get_databases`, `get_tables`, `get_table_schema` |
| Query / execute | SQL editor, `execute_driver_command` (`query` / `execute`) | Implement `query`, `execute`; non-SQL engines use JSON command bodies |
| Export | `DataTable` export, batch export | Standard `QueryResult` rows; no per-driver Host export code |
| Connection UI | `connectionView`: `sql` \| `document` \| `keyvalue` | Set in `meta.ts` |
| EXPLAIN | Query panel when `supportsExplain: true` | Override `supports_explain()` in Rust factory if needed |
| Structure editor | When `structureEditor.enabled` (default true) | Column types / index methods in `meta.ts` |
| Admin DDL | Context menu when `supportsCreateDatabase` etc. | Optional `admin_commands` (e.g. SQL Server) |

Frontend dialect helpers (`src/lib/sqlDialects/extra.ts`) exist for formatting and DDL snippets; they are keyed by `sqlDialect` from meta, not by hardcoded driver lists in feature code.

## Per-driver status

### MongoDB (`mongodb`)

- **Category:** document — `connectionView: 'document'`, `supportsSQL: false`
- **Schema browse:** databases → collections; inferred column types from sample documents
- **Query:** JSON command editor (`find`, aggregation pipeline, insert/update/delete) — see driver crate header in `crates/drivers/mongodb/src/mongodb.rs`
- **Export:** result grid export works like other connections
- **Structure editor:** disabled in meta (`structureEditor.enabled: false`)
- **Data Sync / Transfer:** not supported (document category; pairing rejects non-SQL families)
- **Sync IR adapter:** `MongodbSyncAdapter` exists for future Transfer structure paths

### ClickHouse (`clickhouse`)

- **Category:** SQL — HTTP interface, `sqlDialect: 'clickhouse'`
- **Schema browse:** databases, tables, structure editor with ClickHouse types
- **Query / EXPLAIN:** supported (`supportsExplain: true`)
- **Export:** standard Host export path
- **Backup:** meta marks `supportsBackup: true` (driver-specific backup commands if implemented)
- **Notes:** default `supports_offset()` is true (driver-api); large scans may need driver-specific pagination tuning

### DuckDB (`duckdb`)

- **Category:** SQL — embedded file DB (`connectionMode: 'file'`, `databaseFieldType: 'path'`)
- **Schema browse:** tables/views; optional object kinds include triggers and sequences
- **Query / EXPLAIN:** supported
- **Export:** standard Host export path
- **Notes:** no SSH; single-file workflows similar to SQLite

### SQL Server (`sqlserver`)

- **Category:** SQL — TDS, `sqlDialect: 'sqlserver'`
- **Schema browse:** multi-database; schemas (`dbo` default); routines/triggers/types via `supportedObjectKinds`
- **Query / EXPLAIN:** supported
- **Admin commands:** create/drop database, schema, user (`admin_commands.rs`)
- **Export:** standard Host export path; transaction prefix uses `BEGIN TRANSACTION` via dialect-aware export helper
- **Schema Diff:** the driver implements `MigrationRenderer` / `MigrationCapabilities` / `TypeNormalizer`. IDENTITY rebuilds, routines/triggers/sequences/user-defined types, cross-schema object DDL and object/index features that cannot be proven safe fail closed before execution.
- **Data Sync:** same-family only. Comparison and parameterized writes use the driver's key/ordering rules; identity values are written under a session-scoped `IDENTITY_INSERT` that is cleaned up on table switch, failure, cancellation and before commit. Text/`uniqueidentifier`/`rowversion` keys whose ordering cannot be proven are rejected.
- **Data Transfer:** SQL Server works as source and target, including identity cleanup on the target, 2100-parameter chunking and SQL-file identity wrapping derived from the actual target catalog. Unsupported types, unrepresentable collations and incomplete structure are rejected in preflight.
- **Live evidence:** optional live journeys live in `crates/drivers/sqlserver/e2e/` (see its README); they require `E2E_SQLSERVER_*` and are not part of default `pnpm e2e`.

## Gaps and follow-ups (driver crate scope)

These are **not** Host blockers; improve inside each path driver crate:

| Area | MongoDB | ClickHouse | DuckDB | SQL Server |
|------|---------|------------|--------|------------|
| In-crate unit tests | yes (`mongodb.rs`, `sync_adapter.rs`) | yes (`clickhouse.rs`, `structure.rs`) | yes (`duckdb.rs`, `structure.rs`) | yes (`sqlserver.rs`, `admin_commands.rs`) |
| `tests/` integration | yes (`sync_adapter_smoke`, `command_definitions`; no live server) | yes (`sync_adapter_smoke`, `command_definitions`, `http_query_wiremock`) | yes (`sync_adapter_smoke`, `command_definitions`, `duckdb_embedded_smoke` `:memory:`) | yes (`sync_adapter_smoke`, `command_definitions`; no live server) |
| Driver-owned tests | Rust integration tests under each driver `tests/` directory | Rust integration tests under each driver `tests/` directory | Rust integration tests under each driver `tests/` directory | Rust integration tests under each driver `tests/` directory |
| Host contract matrix | N/A (document) | not in `e2e/contract` | not in `e2e/contract` | not in `e2e/contract` |
| Data Sync | rejected (document category) | same-family only when compiled in | same-family only | same-family only |
| Data Transfer execute | N/A (document) | same-family Insert / Truncate+Insert | same-family Insert / Truncate+Insert | same-family Insert / Truncate+Insert |

Host journeys target the database set declared by the contract matrix. Optional SQL drivers should add instance-backed Rust integration tests under `crates/drivers/<id>/tests/`; native UI journeys belong in the Rune E2E harness.

## Local driver development

See [independent driver development](independent-driver-development.en.md) — path drivers use the same `DatabaseDriver` trait and `.drivers-dev.json` symlink workflow as git drivers, but the source stays in `crates/drivers/<id>/`.

## Related docs

- [AGENTS.md](../../AGENTS.md) — driver selection, codegen, capabilities
- [independent driver development](independent-driver-development.en.md) — git drivers and trait reference
- [packaging.md](packaging.md) — native release packages
