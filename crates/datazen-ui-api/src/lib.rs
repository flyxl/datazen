//! Ports the Rune UI is allowed to call.
//!
//! Hosts provide the [`DesktopAdapter`] implementation. The demo uses
//! [`MemoryWorkspace`] for its in-memory data.

// Keep each unit variant next to its external spelling. Attributes (including
// serde aliases and default variants) still belong to their original type.
macro_rules! wire_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident {
            $($(#[$attr:meta])* $variant:ident => $value:literal,)+
        }
    ) => {
        $(#[$meta])*
        pub enum $name {
            $($(#[$attr])* $variant,)+
        }

        impl $name {
            /// The exact wire spelling.
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $value,)+
                }
            }
        }
    };
}

pub mod native_ai_chat;
pub mod native_ai_profiles;
pub mod native_app_archive;
pub mod native_approvals;
pub mod native_batch_export;
pub mod native_connection_export;
pub mod native_connection_folders;
pub mod native_connection_import;
pub mod native_dashboard_board_create;
pub mod native_dashboard_board_rename;
pub mod native_dashboard_integer_table;
pub mod native_dashboard_layout;
pub mod native_dashboard_sql_add;
pub mod native_dashboard_widget_edit;
pub mod native_dashboard_workflow_widget;
pub mod native_drop_database;
pub mod native_grid_export;
pub mod native_legacy_dashboard_report;
pub mod native_logging;
mod native_mcp_inventory;
pub mod native_mcp_server;
pub mod native_navigator_objects;
pub mod native_query_diagnosis;
pub mod native_reference_preview;
mod native_saved_tunnels;
pub mod native_sql_generation;
mod native_startup_diagnostics;
pub mod native_table_time_display;
pub use native_logging::NativeLogPath;
pub use native_mcp_inventory::{
    NativeMcpClientAction, NativeMcpClientInventory, NativeMcpClientInventoryError,
    NativeMcpClientSnapshot, NativeMcpRuntimeSupport, NativeMcpStdioEdit, NativeMcpStdioReview,
    SavedMcpClientSummary,
};
pub use native_mcp_server::{NativeMcpServerSettings, NativeMcpServerSnapshot};
pub use native_startup_diagnostics::{
    NativeStartupDiagnosticsStatus, NativeStartupDiagnosticsWrite,
};
mod native_installed_language_packs;
mod native_wapp_management;
pub use native_installed_language_packs::{
    NativeInstalledLanguagePack, NativeInstalledLanguagePacksError, NativeLanguagePackInstallError,
    NativeLanguagePackInstallReview, NativeLanguagePackPreview, NativeLanguagePackPreviewError,
    NativeLanguagePackRemovalError,
};
pub use native_wapp_management::{
    NativeWappAction, NativeWappActionDelivery, NativeWappActionError, NativeWappActionOutcome,
    ReviewedWapp, WappListDelivery, WappListError, WappReviewDelivery,
};
mod native_bound_structure;
pub mod native_combined_retention;
pub mod native_legacy_snippets;
pub mod native_query_regex;
pub mod native_query_retention;
pub mod native_saved_delete;
pub mod native_saved_object_filter;
pub mod native_sql_close;
pub mod native_sql_format;
pub mod native_workflow_edit;
pub mod toolbar_query_history_clear;
pub use native_bound_structure::{protected_schema, NativeRelationKind, NativeStructureTarget};
pub mod native_column_stats;
pub use native_saved_tunnels::{
    NativeHttpProxyDefinition, NativeInlineTunnel, NativeSshAgentDefinition, NativeSshAgentFields,
    NativeSshDefinition, NativeSshEdit, NativeSshLeg, NativeSshLegEdit, NativeTunnelDeleteError,
    NativeTunnelDeleteReview, NativeTunnelInspectionRow, NativeTunnelPassword,
    NativeTunnelProbeError, NativeTunnelReferenceStatus, NativeTunnelStoreError,
    NativeWebSocketDefinition,
};
mod demo_adapter;
mod docs_urls;
mod extract_sql;
mod filter_expression;
mod keymap;
mod language_pack_runtime;
pub mod native_er_catalog;
mod row_count_strategy;
// T228: the fenced-block splitter and the SQL probe.
mod ai_memory_patterns;
// T251: the provider preset table, its PRD order and the backend normalizer.
mod ai_providers;
mod any_column_filter;
pub mod cell_types;
mod ai_session_types;
mod ai_store_types;
mod ai_types;
mod backup_progress;
mod base64;
mod chart_types;
mod connection_share_error;
mod connection_types;
mod connection_views;
mod context_items;
mod dangerous_sql;
pub mod dashboard_types;
mod data_sync_bars;
mod data_table_bits;
mod database_types;
mod driver_capabilities;
mod epoch_time;
mod export_data;
mod export_format;
mod filter_types;
mod grid_clipboard;
mod import_connection_file;
mod import_data;
mod job_state;
mod keyset_types;
mod mcp_types;
mod metadata;
mod named_views;
pub mod native_csv_import;
pub mod native_data_sync;
pub mod native_data_sync_explain;
pub mod native_database_transfer;
pub mod native_kv;
pub mod native_migration_profiles;
pub mod native_prompts;
pub mod native_schema_config;
pub mod native_schema_deploy;
pub mod native_table_toolbar;
pub mod native_transfer;
pub mod native_transfer_scope;
mod object_filter;
mod relation_columns;
mod relation_prediction;
mod schema_changing_sql;
mod selection_actions;
mod settings_api;
mod sql_bind_params;
mod sql_completion_context;
mod sql_completions;
mod sql_format;
mod sql_function_registry;
mod sql_generator;
mod sql_transaction_guard;
mod table_schema_for_sql;
mod table_sql_actions;
mod table_structure;
mod tabs;
mod theme_editor_colors;
mod theme_tokens;
mod wapp_bridge;
// `pub mod` — the second public module: the T211 types aggregate (the
// `types/index.ts` port) is the family's ONE import surface, so its module
// path `datazen_ui_api::types::…` is the Rust twin of React's `'../types'`
// import path. Its own re-export surface mirrors the React file's export
// list exactly; the new vocabulary also rides the crate root through the
// `pub use types::{…}` block below, the family convention (see the module's
// docs for the full ownership map and the surface law).
pub mod native_dashboard_delete;
mod query_error_chat_prompt;
mod query_error_redaction;
mod query_execution_risk;
pub mod server_status_trends;
pub mod theme_pack_apply;
pub mod types;

use std::{collections::HashMap, sync::Arc};

pub use ai_memory_patterns::{
    extract_memory_patterns_if_needed, extract_once, HistorySort, MemoryPatternCommands,
    MemoryPatternExtractionInput, MemoryPatternScheduler, QueryHistoryPage, QueryHistoryPageParams,
    SubmitDecision, MEMORY_PATTERN_MIN_OCCURRENCES, MEMORY_PATTERN_WINDOW_DAYS,
};
pub use demo_adapter::DemoAdapter;
pub use docs_urls::{
    build_docs_url, is_chinese_ui_language, DocsSectionId, DOCS_BASE_EN, DOCS_BASE_ZH,
};
pub use extract_sql::{
    extract_sql_from_response, extract_sql_streaming, looks_like_sql, starts_sql_statement,
};
pub use filter_expression::{
    parse_filter_expression, parse_filter_for_apply, token_positions, FilterApplicationError,
    FilterExpression, FilterExpressionLogic, FilterExpressionOperator, FilterExpressionValue,
    ParseFailure,
};
pub use keymap::{
    format_mod_key, format_shortcut_for_display, get_action_shortcut, normalize_shortcut_input,
    to_code_mirror_key_format, to_shortcut_hook_format, KeymapAction, KeymapPreset,
    NativeExecuteShortcut, NativeKeymapSettings, KEYMAP_ACTIONS, KEYMAP_PRESETS,
};
pub use language_pack_runtime::{
    ensure_language_pack_messages, is_builtin_locale, reset_language_pack_runtime_for_tests,
    unload_language_pack, EnsureOutcome, LanguagePackDeps, LanguagePackMessages,
    LanguagePackRuntime, BUILTIN_LOCALES,
};
pub use row_count_strategy::{resolve_count_strategy, CountStrategyInput, NativeTableRowCount};
// T251: the React lib/aiProviders.ts surface — the lookup, the two ordered
// lists, the const aliases and the three pure helpers.
pub use ai_providers::{
    is_known_provider_type, is_local_cli_provider, normalize_ai_providers, provider_preset,
    DEEP_SEEK_PROVIDER, LOCAL_CLI_PROVIDER_TYPES, OLLAMA_PROVIDER, PROVIDER_ORDER,
};
// T291: the React `lib/anyColumnFilter.ts` surface — the expansion, its
// options/result and the type-resolution vocabulary it speaks.
pub use any_column_filter::{
    expand_any_column_filter, AnyColumnExpansion, AnyColumnFilterOptions, ValueSearchTypeGroup,
    ValueSearchTypeScope,
};
pub use cell_types::{
    resolve_cell_type, CellType, CellTypeHints, CellTypeMatch, CellTypeRule,
    DEFAULT_CELL_TYPE_RULES,
};
pub use ai_session_types::ExportFormat;
pub use ai_store_types::{
    AiMemoryMode, AiMemoryScope, ConnectionDiagnosis, ConnectionSolution, McpClientStatus,
    McpServerConfig, McpServerTransport, McpToolInfo, QueryAnalysis, QueryCategory,
    StepExecutionResult, StepStatus, WorkflowExecutionResult, WorkflowListItem, WorkflowVariable,
};
pub use ai_types::{
    AiAgentMode, AiChatAttribution, AiChatContextSnapshot, AiChatInjectionEvent,
    AiChatInjectionSnapshot, AiChatMessage, AiChatResultPreview, AiChatSession, AiDataEgressLevel,
    AiLoadedSkill, AiMemoryCandidatesEvent, AiMemoryCloudPolicy, AiMemoryCorrectionInput,
    AiMemoryCreateInput, AiMemoryEntry, AiMemoryExtractionInput, AiMemoryKind, AiMemoryListParams,
    AiMemoryPage, AiMemoryReference, AiMemoryScopeKind, AiMemorySensitivity, AiMemorySettings,
    AiMemorySource, AiMemorySqlSample, AiMemoryStaleInput, AiMemoryStats, AiMemoryStatus,
    AiMemoryUpdateInput, AiMessageRole, AiMessageStatus, AiModelProfile, AiPreviewCell,
    AiProviderConfig, AiProviderType, AiQuestion, AiQuestionOption, AiSafetyGateConfig,
    AiSessionDetail, AiSessionMessage, AiSessionMessageInput, AiSessionSummary,
    AiSessionUpsertInput, AiSettingsConfig, AiSkillContent, AiSkillSource, AiSkillSummary,
    AiSkillsSettings, AiToolCall, AiToolPermissionPolicy, AiToolResult, AiWriteApplyReceipt,
    AiWriteAuditDecision, AiWriteAuditDecisionKind, AiWriteAuditRecord, AiWriteImpact,
    AiWriteProposal, AiWriteStatement, Bottleneck, BottleneckSeverity, DiagnosisResult,
    ExplainAnalysis, ExplainSuggestion, ModelInfo, PromptTemplate, ProviderListItem,
    StreamChunkPayload, StreamChunkUsage, StreamErrorPayload, DEFAULT_AI_MEMORY_SETTINGS,
    DEFAULT_AI_SKILLS_SETTINGS,
};
pub use backup_progress::{
    append_progress_log, backup_progress_ratio, format_backup_progress, format_restore_progress,
    BackupDumpPhase, BackupProgress, BackupProgressPayload, BackupProgressPhase, ProgressLogPump,
    Translate, KEY_LOG_OMITTED, KEY_PROGRESS_OBJECT, KEY_PROGRESS_PREPARING, KEY_PROGRESS_WRITING,
    KEY_RESTORE_PREPARING, KEY_RESTORE_PROGRESS, KEY_RESTORE_SUCCESS, KEY_RESTORING, KEY_SUCCESS,
    MAX_PROGRESS_LOG_CHARS, MAX_PROGRESS_LOG_LINES,
};
pub use base64::{base64_to_bytes, bytes_to_base64, Base64DecodeError};
pub use chart_types::{
    AggregationType, ChartConfig, ChartDataPoint, ChartDataPointValue, ChartField,
    ChartRecommendation, ChartSortBy, ChartType, InferredFieldType,
};
pub use connection_share_error::{
    format_connection_import_success, ipc_connection_share_error, translate_connection_share_error,
    ConnectionImportResult, ShareErrorSource,
};
pub use connection_types::{
    ConnectionConfig, ContextEntry, DatabaseObject, DatabaseObjectKind, DatabaseType,
    DriverCapabilities, ExplainPlanDetail, ExplainPlanNode, ExplainResult, ForeignKeyDeferrability,
    ForeignKeyInfo, ForeignKeyTargetRef, ForeignKeyTargetResolution, HttpProxyScheme,
    HttpProxyTunnelConfig, IndexInfo, PrivilegeGrant, QueryHistoryEntry,
    ResolveForeignKeyTargetsRequest, SavedTunnel, SavedTunnelKind, ServerInfo, SshAuthMethod,
    SshTunnelConfig, SslMode, TableInfo, TableSchema, TableType, TunnelKind, Value, WebSocketMode,
    WebSocketTunnelConfig, PINNED_GROUP_KEY, RECENT_CONNECTION_LIMIT, RECENT_GROUP_KEY,
};
pub use connection_views::{
    ConnectionOpenTarget, ConnectionViewActions, ConnectionViewProps, NewQueryContext,
    NodeContextMenuPayload, ObjectKind, TableContextInput, TableSqlActionKind,
};
pub use context_items::{split_context_items, ContextItem, ContextKind, SplitContextItems};
pub use native_data_sync::{
    format_cell, operation_allowed, DataSyncExecutionOutcome, DataSyncOperation, DataSyncRowChange,
    SyncOptions, PAGE_SIZE,
};
pub use epoch_time::iso_from_epoch_ms;
pub use mcp_types::{
    mcp_qualified_name, McpHttpResponse, WebMcpConnectedServer, WebMcpServerConfig, WebMcpToolInfo,
};
// The T159 dashboard vocabulary (see `dashboard_types`' docs): every
// name the React facade re-exports rides the crate root, but the display
// `DashboardWidget` (the N13 stub above owns the root name) and the
// module-local serde `ExecutionTarget` family stay module-path only —
// the mounting note there rules the split.
pub use dangerous_sql::{
    classify_risk, is_dangerous_write_statement, normalize_fullwidth, scan_sql,
    sql_contains_dangerous_write, SigKind, SigTok, SqlRiskAssessment, SqlRiskClassification,
    SqlRiskFinding, SqlRiskFindingType, SqlStatementRange, SqlStatementRisk, SqlToken,
    SqlTokenKind, DESTRUCTIVE_VERBS, FALSE_SQL_VALUES, MAIN_VERBS, READ_VERBS, WHERE_NEEDS_VERBS,
    WRITE_VERBS,
};
pub use dashboard_types::{
    clamp_refresh_sec, normalize_refresh_policy, should_warn_refresh_sec, AlertChannel,
    AlertMetric, AlertMetricAgg, AlertMetricKind, AlertOperator, AlertRule,
    CreateWidgetFromSqlParams, CreateWidgetFromWorkflowParams, CreateWidgetResult, Dashboard,
    DashboardLayout, DashboardWorkflowRef, MonitorEmailSettings, MonitorGrant,
    MonitorScheduleGrantSummary, MonitorScope, MonitorSettings, RefreshMode, RefreshPolicy,
    RunIndexEntry, UpdateHiddenWidgetSqlParams, ViewMode, WidgetLayout, WidgetRun, WidgetRunStatus,
    DEFAULT_MONITOR_SETTINGS, DEFAULT_REFRESH, MIN_REFRESH_SEC, REFRESH_WARN_BELOW_SEC,
};
pub use data_sync_bars::{
    resolve_action_note, ActionNote, ActivePairing, SyncPairingPath, TranslateFn,
    EXPERIMENTAL_HINT_KEY, EXPERIMENTAL_PAIR_KEY, PATH_DIRECT_KEY, PATH_IR_KEY, PATH_TEST_ID,
    SUPPORTED_CLASS, UNSUPPORTED_CLASS, USE_TRANSFER_HINT_KEY,
};
// The T188 filter vocabulary: the aggregate (`types/index`) re-exports
// everything `types/filters.ts` declares, so the crate root carries the
// same names.
pub use data_table_bits::{density_row_height_delta, row_height_for_density, DATA_TABLE_ROW_HEIGHT};
pub use database_types::{
    default_escape_sql_value, escape_ident, format_connection_addr, get_db_icon, get_db_label,
    get_driver_icon_map, get_driver_icon_parents, get_escape_sql_value,
    normalize_index_database_field, normalize_index_database_field_default,
    sort_db_types_by_popularity, ConnectionAddrInput, ConnectionMode, DatabaseRegistry,
    DatabaseTypeMeta, DbIconInfo, EscapeSqlValue, PopularityValue, SqlValueEscaper, SshTunnelAddr,
    DB_TYPE_POPULARITY_ORDER, DEFAULT_MAX_DATABASE_INDEX,
};
pub use driver_capabilities::{
    capabilities_for_db_session, has_schema_level, relation_schema_for, supports_offset,
    CapabilityAnswer, SessionCapabilitiesEntry,
};
pub use export_data::{
    BatchExportDataFormat, BatchExportMode, BatchExportOutputMode, ExportDataFormat,
    ExportDataScope, ExportScope,
};
pub use export_format::{
    apply_csv_formula_guard, build_provided_export_filename, bytes_to_xlsx_cell, csv_cell,
    csv_rows, default_escape_sql_literal, escape_sql_ident, escape_sql_literal, format_extension,
    format_rows_as_text, format_rows_as_xlsx, format_sql_insert_script, format_sql_update_script,
    mysql_escape_sql_literal, render_export_text, sql_quote_char, text_mime_type, to_xlsx_cell, tsv_rows,
    update_key_column, xlsx_sheet_rows, BinaryExportResult, ExportColumn, ExportFormatError,
    FormatRowsOptions, TextExportLayout, TextExportResult, XlsxCellValue, SQL_INSERT_BATCH_SIZE,
    XLSX_MIME_TYPE,
};
pub use filter_types::{
    FilterCondition, FilterConnector, FilterOperator, DIALECT_FILTER_OPERATORS,
    EXISTING_FILTER_OPERATORS, SHARED_FILTER_OPERATORS,
};
pub use grid_clipboard::{
    escape_csv_field, escape_html_cell_text, escape_markdown_cell_text_value,
    escape_markdown_field, row_to_named_record, serialize_cells, serialize_clipboard_cells,
    serialize_data_table_column_values, serialize_data_table_rows_as_csv,
    serialize_data_table_rows_as_json, serialize_data_table_rows_as_tsv, ClipboardFormat,
    ClipboardFormat as SerializeFormat, SerializeCellsOptions,
};
pub use import_connection_file::{
    import_file_display_name, import_file_password_policy, ImportPasswordPolicy, ImportPreview,
    ImportedConnectionSpec,
};
pub use import_data::{
    decode_import_base64, decode_import_text, dedupe_columns, detect_csv_delimiter,
    detect_import_format, generate_insert_sql, is_supported_encoding, parse_csv_import,
    parse_csv_import_bounded, parse_import_data, parse_json_import, parse_xlsx, parse_xlsx_import,
    CsvParseOptions, ImportDiagnostic, ImportEmptyFieldPolicy, ImportFormat, ImportParseError,
    ImportParseErrorKind, ImportParseResult, ImportTextDecoder, JsonParseOptions, ParsedData,
    Utf8TextDecoder, XlsxBookReader, XlsxParseOptions, XlsxParseResult, XlsxWorkbook,
    IMPORT_ENCODINGS,
};
pub use job_state::{JobState, ProgressSnapshot};
pub use keyset_types::{
    CursorValue, KeysetUnavailableReason, OrderColumn, PagePagingInfo, PagingMode,
};
pub use metadata::{
    check_temporary_result, is_provenance_current, metadata_batch_bucket, metadata_cache_key,
    metadata_config_bucket, metadata_session_key, read_temporary_result, BatchFlush,
    CurrentCallContext, CurrentProvenanceContext, ExecutionTarget, InvalidationDecision,
    InvalidationReason, MetadataBatcher, MetadataBatcherOptions, MetadataClock,
    MetadataIdentityInput, MetadataSessionIdentity, MetadataTarget, NamespaceTarget, ObjectTarget,
    ResultProvenance, SessionHandle, TemporaryResult,
};
pub use named_views::{
    build_named_view_export, is_host_filter_operator, named_view_scope_key, named_views_available,
    normalize_view_name, normalized_name_key, parse_named_view_export, read_view_filters,
    resolve_import_name, sort_named_views, view_from_table_state, view_names_equal,
    views_for_scope, BackendClientCapabilities, ImportNames, NamedView, NamedViewExportFile,
    NamedViewScope, PortFilterCondition, TableStateForView, ViewFilterReadout,
    ViewFromTableStateOptions, NAMED_VIEW_EXPORT_VERSION,
};
pub use native_kv::search::{
    NativeKvAllMatchOrigin, NativeKvAllSearchAction, NativeKvAllSearchBatch, NativeKvAllSearchDelivery,
    NativeKvAllSearchHit, NativeKvAllSearchReply, NativeKvAllSearchRequest, NativeKvAllSearchTarget,
    NativeKvSearchBatch, NativeKvSearchDelivery, NativeKvSearchRequest, NativeKvStringSearchAction,
    NativeKvStringSearchBatch, NativeKvStringSearchDelivery, NativeKvStringSearchError,
    NativeKvStringSearchHit, NativeKvStringSearchOutcome, NativeKvStringSearchOwner,
    NativeKvStringSearchReply, NativeKvStringSearchRequest,
};
pub use native_csv_import::{
    ImportColumnPair, ImportCommitMode, ImportErrorStrategy, ImportFinalStatus, ImportProgress,
    ImportProgressStatus, ImportRowFailure, ImportRunResult,
};
pub use object_filter::{
    filter_table_items, get_object_filter, is_system_database_name, is_system_schema_name,
    match_name_pattern, matches_table_name_filter, object_filter_from_options,
    should_show_database, should_show_schema, with_object_filter_options, NameWildcard,
    ObjectFilterPrefs,
};
pub use relation_columns::{ReadColumnsRow, RelationColumn, RelationColumns, RelationRef};
pub use relation_prediction::from_er_catalog::from_verified_catalog;
pub use relation_prediction::{
    is_generic_key_name, normalize_data_type, normalize_identifier, predict_relations,
    related_table_boost_map, related_table_hints, singularize, split_identifier_words,
    to_prediction_table_from_schema, to_prediction_tables_from_schemas, type_family, ColumnPair,
    DeclaredForeignKey, EvidenceWeights, PredictionColumn, PredictionEvidence,
    PredictionEvidenceCode, PredictionOptions, PredictionTable, PredictionTier, RelatedTableHint,
    RelatedTableOrigin, RelationCandidate, TypeFamily, DECLARED_RELATION_BOOST,
    DEFAULT_AMBIGUITY_MARGIN, DEFAULT_HIGH_THRESHOLD, DEFAULT_MEDIUM_THRESHOLD, EVIDENCE_WEIGHTS,
    PREDICTED_RELATION_BOOST,
};
pub use schema_changing_sql::{
    is_data_modifying_statement, is_schema_changing_statement, is_schema_mutating_statement,
    mask_semicolons_in_literals, split_sql_statements, sql_contains_data_modifying,
    sql_contains_schema_changing_ddl, sql_may_mutate_schema,
};
pub use native_transfer::{
    SCHEMA_DIFF_LIMITATIONS_DISMISSED_KEY, TRANSFER_LIMITATIONS_DISMISSED_KEY,
};
pub use selection_actions::{RowSelection, SelectionOpts};
pub use server_status_trends::{
    align_timestamp, card_rate_from_history, compute_trend_time_axis, desired_tick_count,
    format_byte_rate, format_bytes, format_rate, latest_series_value, number_from, pick_tick_step,
    update_trend_history, CommandKey, StatusRecord, TrendAxisOptions, TrendKind, TrendPoint,
    TrendPrevSample, TrendSeries, TrendSeriesDef, TrendTimeAxis, TrendUpdateInput,
    TrendUpdateResult, COMMAND_KEYS, DEFAULT_MIN_WINDOW_MS, DEFAULT_REFRESH_PERIOD_MS, HISTORY_MAX,
    HISTORY_WINDOW_MS, TICK_STEP_CANDIDATES_MS, TREND_SERIES,
};
pub use settings_api::{
    BuiltinLanguage, EditorFontFamily, NativeColumnPresentationOverrideUpdate,
    NativeDriverSettingsCapability, NativeDriverSettingsChoice, NativeDriverSettingsContribution,
    NativeDriverSettingsOption, NativeEditorCompletionQuotePolicy, NativeTimestampRendererUpdate,
    NativeValuePresentationUpdate,
    Setting, SettingsApi, SqlSyntaxTheme, DEFAULT_EDITOR_FONT_SIZE, DEFAULT_QUERY_RESULT_LIMIT,
    MAX_EDITOR_FONT_SIZE, MIN_EDITOR_FONT_SIZE,
};
pub use sql_bind_params::{
    build_bind_payload_v2, coerce_param_value, default_dialect_policy, get_param_label,
    is_sensitive_param_name, param_fingerprint, params_to_payload, parse_sql_param_occurrences,
    parse_sql_params, sensitive_param_names, substitute_sql_params, ParamValue, SqlBindPayloadV2,
    SqlParam, SqlParamDialectPolicy, SqlParamFilter, SqlParamKind, SqlParamOccurrence,
    SqlParamOccurrenceV2, SqlParamStableId, SqlParamSyntax, DEFAULT_ENABLE_AT,
    DEFAULT_ENABLE_DOLLAR_NAMED, DEFAULT_ENABLE_DOLLAR_POSITIONAL, DEFAULT_ENABLE_QUESTION,
    DEFAULT_ENABLE_TEMPLATE,
};
pub use sql_completion_context::{
    contextual_keyword_completion, contextual_schema_completion, detect_alias_dot_context,
    extract_qualifier_parts, filter_completions_by_kind, filter_keywords_by_kind,
    infer_sql_completion_kind, is_table_context, last_bare_sql_keyword,
    last_bare_sql_keyword_with_offset, CompletionContextInput, CompletionOption, CompletionOutcome,
    CompletionResult, CompletionSourceFn, SqlCompletionKind, COLUMN_CONTEXT_ALLOWED_KEYWORDS,
    TABLE_CONTEXT_ALLOWED_KEYWORDS,
};
pub use sql_completions::{
    keyword_completions, sql_function_completions, SqlFunctionCompletion,
    DEFAULT_SQL_COMPLETION_DIALECT, SQL_COMPLETION_KEYWORDS,
};
pub use sql_format::{
    default_sql_format_options, format_sql, sql_format_indentation, sql_format_language,
    SqlDialectLookup, SqlFormatConfig, SqlFormatRequest, SqlFormatter, SqlIndent,
    DEFAULT_BREAK_BEFORE_BOOLEAN_OPERATORS, DEFAULT_INDENT_STYLE, DEFAULT_KEYWORD_CASE,
    DEFAULT_LINES_BETWEEN_QUERIES, LANGUAGE_MAP,
};
pub use sql_function_registry::{
    build_function_completions, common_functions, get_driver_functions, get_function_entries,
    resolve_dialect_family, to_sql_function_completions, DriverFunctionMeta,
    DriverFunctionRegistry, FunctionCompletion, FunctionEntry, FunctionParam,
    COMMON_FUNCTION_NAMES, DIALECT_ALIASES,
};
pub use sql_generator::{
    format_table_identifier, generate_table_sql, BaseTableSqlGenerator, GeneratedSqlType,
    TableSqlDialect,
};
pub use sql_transaction_guard::{
    analyze_transaction_sql, is_aborted_transaction_error, strip_sql_noise, TransactionSqlAnalysis,
};
pub use table_schema_for_sql::{
    build_pseudo_table_schema, fetch_table_schema_for_sql_generation,
    generate_table_sql_with_fallbacks, FetchTableSchemaInput, GenerateFallbackOptions,
    ReadCachedSchema, ReadColumnsValue, ReadRelationColumns,
};
pub use table_sql_actions::{
    build_no_primary_key_edit_template, build_query_open_context, build_safe_table_sql_template,
    build_table_context, build_table_sql_action, build_table_sql_actions, no_primary_key_edit_spec,
    quote_table_identifier, QueryOpenContext, QueryOpenFocus, QueryOpenSource, SqlActionExecution,
    TableActionInput, TableContext, TableSqlAction, TableSqlActionSpec, TABLE_SQL_ACTION_KINDS,
};
pub use table_structure::{
    ColumnDraft, ColumnSpec, ForeignKeySpec, InboundRef, IndexSpec, NativeForeignKeyActions,
    NativeForeignKeyActionsRequest, NativeIndexChange, NativeIndexReview, NativeIndexReviewReply,
    NativeReviewedIndexPlan, StructureColumnDetail, TableStructure,
};
pub use tabs::{Tab, TabKind, Tabs};
pub use theme_editor_colors::{
    is_sql_syntax_theme_id, Palette, SqlSyntaxPreset, SQL_SYNTAX_PRESETS,
};
pub use theme_pack_apply::{
    classify_theme_pack, encode_wapp_theme_pack_id, invalid_wapp_theme_id_error,
    join_relative_path, mime_for_path, parse_charts_json, parse_wapp_theme_pack_id,
    plan_theme_pack_apply, probe_icon, rewrite_css_urls, unknown_theme_pack_error, NativeThemePack,
    ThemePackApplyPlan, ThemePackApplyResult, ThemePackSelection, THEME_PACK_APPLY_GAP,
    THEME_PACK_CHANGED_EVENT, THEME_PACK_STYLE_ID, WAPP_THEME_PACK_PREFIX,
};
pub use theme_tokens::{
    build_theme_snapshot, ThemeSnapshot, ThemeSnapshotInput, THEME_SNAPSHOT_VERSION, THEME_TOKENS,
    THEME_TOKENS_DOM_GAP,
};
pub use types::{
    is_valid_mcp_server_id, AppSettings, ChangedColumnDiff, CheckConstraintDiffEntry,
    ColumnDiffEntry, ColumnInfo, CommandAccessLevel, CommandCategory, Counter, DefaultTableSort,
    DriverCommandDefinition, DriverCommandMetadata, DriverSaveDialogSpec, ErrorHandlingConfig,
    ErrorHandlingStrategy, FavoriteQuery, GridDensity, HistoryEntry, HistoryListItem, Id,
    KeyDetail, KeyEntry, KeyScanResult, LogLevel, McpApprovalDecision, McpApprovalRequest,
    McpAuditDecision, McpAuditRecord, McpHttpStatus, McpHttpTransport, McpPermissionMode,
    MergeSource, MultiQueryResult, OnboardingState, QueryResult, QueryStreamEvent,
    ResultCompleteness, RuntimeResultBinding, SessionContext, SessionContextConfidence,
    SortCondition, SqlExecutionStrategy, SqlFormatOptions, StatementResult, SyncObjectKind,
    TableCompareStatus, TableComparison, TableDataResult, TableOptionsDiff, TableOptionsSnapshot,
    TableSchemaDiff, Timestamp, TransactionState, TransformColumn, TunnelSource, TunnelUsage,
    WorkflowBlock, WorkflowBlockRetry, WorkflowBlockType, WorkflowDefinition,
    WorkflowExecuteRequest, WorkflowIdRequest, WorkflowOutput, WorkflowRunGetRequest,
    WorkflowRunListItem, WorkflowRunRecord, WorkflowRunsListRequest, WorkflowSaveRequest,
    WorkflowSchedule, WorkflowStep, WorkflowStepType, WorkflowVisibility, WorkflowYamlSaveRequest,
    WritableMapping,
};
pub use wapp_bridge::{
    as_nonempty_string, err_envelope, host_ready_envelope, is_request_envelope,
    is_wapp_command_allowed, looks_like_not_found, ok_envelope, parse_command_invoke,
    parse_i18n_key, parse_notify, parse_request, parse_storage, response_type_of, route_for,
    theme_apply_envelope, theme_snapshot_value, timeout_disposition, to_public_connection,
    AttachBridgeOptions, BridgeApiError, BridgeConnectionSummary, BridgeEffect, BridgeErrorCode,
    BridgeErrorPayload, BridgeState, BridgeTarget, CommandInvokeInput, ConnectionConfigLike,
    NotifyInput, StorageInput, TimeoutDisposition, WappBridge, WappBridgeHost, WappErrEnvelope,
    WappOkEnvelope, WappRequestEnvelope, WappResponseEnvelope, API_ROUTES, BRIDGE_CHANNEL,
    BRIDGE_ERROR_CODES, ERROR_MESSAGE_LIMIT_CHARS, MAX_INFLIGHT_REQUESTS, MAX_REQUEST_ID_CHARS,
    NOTIFY_MIN_INTERVAL_MS, REQUEST_TIMEOUT_MS, SESSION_REQUEST_LIMIT, WAPP_BRIDGE_DOM_GAP,
    WAPP_BRIDGE_EVENT_GAP, WAPP_BRIDGE_HANDLER_GAP, WAPP_BRIDGE_IPC_GAP, WAPP_BRIDGE_SURFACE,
    WAPP_COMMAND_DENYLIST,
};
// (all names already rooted above)
pub use query_error_chat_prompt::{
    build_native_query_error_chat_prompt, MAX_PROMPT_ERROR_LENGTH, MAX_PROMPT_SQL_LENGTH,
};
pub use query_execution_risk::{
    assess_classified_execution_risk, assess_execution_risk, host_guard_would_block,
    ExecutionRiskDecision, ExecutionRiskMode, HardBlockReason, HostGuardMode,
    QUERY_EXECUTION_RISK_GAP,
};

// Runtime workspace contracts have dedicated domain owners. These explicit
// exports preserve the established API at the crate root.
mod workspace_connection;
pub use workspace_connection::{
    Catalog, ConnectionProbeError, ConnectionProfile, DatabaseNode, NativeValueSearchScope,
    SavedConnectionOptions, SchemaNode, Session, ValueSearchHit,
};
mod query_result_contract;
pub use query_result_contract::{
    NativePublishedQueryResults, NativeQueryArtifact, NativeQueryDatabase, NativeQueryEdit,
    NativeQueryEditPlan, NativeQueryEdits, NativeQueryEditsOutcome, NativeQueryExportRequest,
    NativeQueryPage, NativeQueryScriptPage, NativeQueryToolTarget, NativeSelectLimit,
    QueryDatabaseContext, WorkspaceSqlFileTarget,
};
mod table_grid_contract;
pub use table_grid_contract::{
    BinaryCellEdit, BinaryCellOriginal, CellEditBatch, CellEditPreview, CellEditReview, ColumnFilter,
    ColumnSort, NativeCellCopyKind, NativeTablePage, RowEdit, TablePage,
    NATIVE_BINARY_CELL_EXTENSIONS, NATIVE_BINARY_CELL_FILE_BYTES, NATIVE_BINARY_PREVIEW_CELL_BYTES,
    NATIVE_BINARY_PREVIEW_PAGE_BYTES, NATIVE_BINARY_PREVIEW_PAGE_CELLS,
};
mod workspace_workflow;
pub use workspace_workflow::{NativeWorkflowRun, Workflow, WorkflowCsvTable, WorkflowStepResult};
mod workspace_dashboard;
pub use workspace_dashboard::{
    DashboardWidget, NativeDashboardBoard, NativeDashboardCaptureError, NativeDashboardCatalogError,
    NativeDashboardQueryChart, NativeDashboardQueryChartConfigOutcome,
    NativeDashboardQueryChartConfigRevision, NativeDashboardQueryChartConfigUpdate,
    NativeDashboardQueryChartConfigUpdateError, NativeDashboardQueryRefresh,
    NativeDashboardQueryRunDetail, NativeDashboardQueryRunScope, NativeDashboardQueryRunStatus,
    NativeDashboardQueryRunSummary, NativeDashboardQueryViewState, NativeDashboardQueryViewUpdate,
    NativeDashboardReadback, NativeDashboardWidgetIdentity, NativeDashboardWidgetSource,
    NativeWorkflowDashboardBindError, NativeWorkflowDashboardBinding, NativeWorkflowDashboardTarget,
};
mod sql_workspace_library;
pub use sql_workspace_library::{
    FavoriteSpec, GlobalQueryHistoryEntry, GlobalQueryHistoryEpoch, GlobalQueryHistoryOrder,
    GlobalQueryHistoryPage, GlobalQueryHistoryRequest, QueryHistoryRecord, QueryHistorySnapshot,
    Snippet, SnippetMetadata, ToolbarFavoriteRow, ToolbarFavoritesError, ToolbarFavoritesOwner,
    ToolbarFavoritesSnapshot, ToolbarQueryHistoryEffectiveScope, ToolbarQueryHistoryEntry,
    ToolbarQueryHistoryGroup, ToolbarQueryHistoryScope, ToolbarQueryHistorySearchError,
    ToolbarQueryHistorySearchPage, ToolbarQueryHistorySearchRequest,
    TOOLBAR_QUERY_HISTORY_SEARCH_MAX_BYTES,
};
mod workspace_preferences;
#[doc(hidden)]
pub use workspace_preferences::NativeGeneralLocaleEntryDelivery;
pub use workspace_preferences::{
    NativeFkPrediction, NativeMcpLaunchPermission, NativeNewQueryShortcut,
};
mod native_file_outputs;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use native_file_outputs::is_owned_binary_picker_destination;
pub use native_file_outputs::{NativeBinaryFileSaveOutcome, NativeErExportFormat};

pub mod native_query_tool_metadata;

mod connection_draft;
pub use connection_draft::{ConnectionDraft, ConnectionMutationStart};

pub use datazen_sql::table_read::{
    CountStrategy as NativeTablePlanCount, TableReadPreviewSql as NativeAppliedTablePlan,
};

pub mod native_admin_create;
pub mod native_create_table;
pub mod native_table_transaction;

// Adjacent optional ports with the same unsupported behavior share one fallback.
// Keep required methods, custom errors and delegating defaults explicit.
macro_rules! desktop_fallback {
    ($fallback:expr; $($(#[$doc:meta])* fn $method:ident $params:tt -> $result:ty;)+) => {
        $(
            $(#[$doc])*
            fn $method $params -> $result { $fallback }
        )+
    };
}

pub mod ports;
/// The desktop host's seam into the shared UI. The desktop process wires it
/// one use case at a time — H3 fills in `list_connections`, H4
/// `read_table_page`, H5 `commit_cells` — and until a method is wired it
/// answers with the fixed error, which the UI displays while the memory port
/// answers instead.
///
/// N1 adds the job twin of those use cases: work that can take real time (a
/// live driver IO) goes through [`DesktopAdapter::begin_job`] and comes back
/// through [`DesktopAdapter::poll_jobs`], so the UI's frame loop never
/// blocks. The synchronous methods stay the in-memory world's path; adapters
/// that answer every request quickly simply leave `begin_job` declined.
pub use ports::{BackupWindowProfile, BackupWindowSession, DesktopAdapter, NativeBackupSource};

mod adapter_messages;
pub use adapter_messages::{
    AdapterDelivery, AdapterJob, DashboardReadFailure, NativeChartExportOwner, NativeQueryBlockReason,
    NativeWorkflowRunScope, QueryExecutionStats,
};

mod unsupported_adapter;
pub use unsupported_adapter::{UnimplementedAdapter, DESKTOP_NOT_IMPLEMENTED};

mod memory_workspace;
pub use memory_workspace::{MemoryTableDraft, MemoryWorkspace, QueryApi, WorkspaceApi};

#[cfg(test)]
mod tests;
