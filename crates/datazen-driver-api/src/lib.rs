//! Public API for DataZen database driver plugins.
//!
//! External drivers depend on this crate and implement [`DatabaseDriver`].
//! They register themselves at link time via the [`register_driver!`] macro,
//! which uses the [`inventory`] crate for zero-code discovery in the host binary.
//!
//! A driver that produces events for a user-facing surface declares a
//! [`DriverEventOutlet`] and registers it the same way; the host installs
//! its own form-neutral [`DriverEventSink`] at startup. See [`event_sink`].

pub use async_trait::async_trait;
pub use inventory;

pub mod backup_dialect;
pub mod capabilities;
pub mod capability_domains;
pub mod catalog;
pub mod command;
pub mod command_catalog;
pub mod dialect;
pub mod documents;
pub mod event_sink;
mod explain_plan;
mod factory;
pub mod filters;
pub mod host_profile;
pub mod keyset;
pub mod mock_driver;
pub mod namespace;
pub mod query_editor;
mod query_stream;
pub mod resource;
pub mod resource_adapter;
pub mod restore_sql;
mod restore_sql_target;
pub mod result_origin;
pub mod verified_table_read;
pub mod retained_report;
mod reuse;
pub mod schema_catalog_commands;
pub mod schema_dependencies;
pub mod schema_metadata;
pub mod schema_migration;
pub mod schema_object_commands;
pub mod schema_object_sql;
pub mod schema_objects;
pub mod schema_scope_mapping;
pub mod session;
pub mod sql_builder;
/// Re-exported at the root because `DatabaseDriver`'s expression-aware write
/// methods (DBR-05) take it in their public signatures — a type the trait API
/// exposes must be reachable without spelling the module path.
pub use sql_builder::SetColumnValue;
pub mod sql_dump;
pub mod sql_target;
#[cfg(feature = "sqlite-retained-main")]
#[doc(hidden)]
pub mod sqlite_retained_main;
pub mod sqlite_structure;
pub mod sync;
mod sync_taxonomy;
mod traits;
pub mod transfer_column_type;
pub mod transfer_create_ddl;
mod tunnel_types;
mod types;

pub use backup_dialect::{BackupDialect, LegacyBackupDialect};
// F3 第一刀：两个纯文本模块下沉到 driver-support，函数体不再在本 crate。
// 模块级 re-export 保住历史路径（下游 `datazen_driver_api::sql_split::…`、
// crate 内 `crate::sql_split::…` 均不变）。
pub use capability_domains::{BackupSupport, DataSupport};
pub use catalog::{CatalogReader, LegacyCatalogReader};
pub use command::{
    check_command_access, execute_command_definition, execute_command_definition_for,
    explain_command_definition, query_command_definition, query_command_definition_for,
    query_only_command_definitions, query_stream_command_definition, required_access_level,
    statement_command_definitions, validate_command_input, CommandAccessLevel, CommandCategory,
    CommandResult, DriverCommandDefinition, DriverCommandMetadata, DriverSaveDialogSpec,
};
pub use command_catalog::{CommandCatalog, LegacyCommandCatalog};
pub use datazen_driver_support::sql_split::{SqlStatementScanner, Utf8ChunkDecoder};
pub use datazen_driver_support::{sql_identifiers, sql_split};
pub use dialect::{BoundParameterLimit, LegacySqlDialect, SqlDialect};
pub use event_sink::{iter_event_outlets, DriverEvent, DriverEventOutlet, DriverEventSink};
pub use explain_plan::{normalize_mysql_explain_plan, normalize_postgres_explain_plan};
pub use factory::*;
pub use host_profile::{
    driver_is_key_value, driver_server_profile, driver_supports_index_changes,
    registered_driver_profile, registered_driver_profiles, registered_migration_targets,
    registered_native_migration_targets, reverse_validation_required, server_transfer_supported,
    validate_transfer_truncate, DriverHostProfile, RegisteredDriverProfile, ServerProfile,
    UNSUPPORTED_SERVER_TRANSFER_PAIR,
};
pub use query_stream::{
    append_select_limit, emit_execute_statement, emit_multi_query_as_stream, stream_decoded_rows,
    QueryRowBatcher, QueryStreamCallback, QueryStreamEvent, QUERY_STREAM_BATCH_SIZE,
};
pub use result_origin::{
    ResultColumnOrigin, ResultObjectKind, ResultOrigin, ResultOriginDetail, ResultShape,
    ResultTableRef, SetOperation, UndeterminableReason,
};
pub use reuse::ReuseDriver;
pub use schema_catalog_commands::{
    execute_schema_catalog_command, is_schema_catalog_command, parse_databases_from_command,
    parse_table_schema_from_command, parse_tables_from_command, schema_catalog_command_definitions,
    try_execute_schema_catalog_command,
};
pub use schema_dependencies::SchemaObjectDependencies;
pub use schema_migration::{
    format_type, migration_object_kind, parse_type_parts, split_sequence_definition,
    validate_check_expression, validate_migration_identifier, validate_object_definition,
    validate_object_definition_with_identity, validate_sequence_definition_with_identity,
    validate_type_definition_with_identity, validate_view_definition, LegacySchemaMigration,
    MigrationCapabilities, MigrationColumn, MigrationOperation, MigrationRenderer,
    MigrationRequirement, MigrationRisk, MigrationRoutine, MigrationSequence, MigrationStatement,
    MigrationTrigger, MigrationType, MigrationView, SchemaMigration, TypeNormalizer,
};
pub use schema_object_commands::{
    execute_schema_object_command, extract_object_ddl_checked, is_schema_object_command,
    schema_object_command_definitions,
};
pub use schema_objects::{dialect_family, DatabaseObject, ObjectKind, PrivilegeGrant};
pub use schema_scope_mapping::{
    MySqlViewMetadata, SchemaObjectScopeDependency, SchemaObjectScopeMapping,
};
pub use sql_dump::{RestoreSession, RestoreStatementGuard};
pub use sql_target::{
    qualify_attach_alias, qualify_database_inline, qualify_db_schema, qualify_schema_inline,
    qualify_sql_with, QualifiedSql, QualifierQuote, SqlTarget,
};
pub use sync::{
    BoxedSyncAdapter, DecimalKey, IRColumn, IRDefault, IRForeignKey, IRIndex, IRTable,
    IRTableObjects, IRType, SyncAdapterFactory, SyncKeyCollation, SyncKeyContract, SyncKeyKind,
    SyncKeyNullPolicy, SyncKeyValue, SyncSourceAdapter, SyncTargetAdapter,
};
pub use sync_taxonomy::{normalize_driver_id, sync_category_of, sync_family_of};
pub use traits::filter_contract;
pub use traits::*;
pub use tunnel_types::{
    HttpProxyTunnelConfig, SavedTunnel, SavedTunnelSummary, TunnelKind, TunnelUsage,
    WebSocketTunnelConfig,
};
pub use types::*;

/// Protocol version for the driver API.
///
/// Bump this when making breaking changes to `DatabaseDriver`,
/// `DatabaseDriverFactory`, or `ResourceProvider` traits.
///
/// 4 → 5: `ResourceProvider` gained the required `close_handle` method (§6.5
/// per-handle close). Every impl — in-tree and out-of-tree — has to spell out
/// what it does with a session-scoped handle, so this is a source break.
///
/// 5 → 6: `ResourceProvider` gained the required `connection_handle` method for
/// Host metadata adapters. Implementations must return only a validated,
/// already-held connection, so this is a source break.
///
/// [`MIN_PROTOCOL_VERSION`] deliberately stayed at 1: raising it is a product
/// decision about which old plugins keep loading, not a consequence of this
/// break, and the protocol gate keeps the two apart (see
/// `docs/architecture/backend/drivers.md` §2.5).
pub const PROTOCOL_VERSION: u32 = 6;

/// Minimum protocol version the host still supports.
///
/// Plugins with version < MIN will be rejected; those between MIN and current
/// will run in degraded mode (missing capabilities default to `false`).
pub const MIN_PROTOCOL_VERSION: u32 = 1;
