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
// T272: the query-error AI action adapters — pure descriptors over raw JSON.
mod ai_query_actions;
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
mod data_sync_run_state;
mod data_table_bits;
mod database_types;
mod diff_detail;
mod dismiss_prefs;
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
mod schema_diff_limitations_prefs;
mod selection_actions;
mod settings_store;
mod sql_bind_params;
mod sql_completion_context;
mod sql_completions;
mod sql_format;
mod sql_function_registry;
mod sql_generator;
mod sql_transaction_guard;
mod table_schema_for_sql;
mod table_sql_actions;
mod tabs;
mod theme_editor_colors;
mod theme_tokens;
mod transfer_limitations_prefs;
mod wapp_bridge;
// `pub mod` — the second public module: the T211 types aggregate (the
// `types/index.ts` port) is the family's ONE import surface, so its module
// path `datazen_ui_api::types::…` is the Rust twin of React's `'../types'`
// import path. Its own re-export surface mirrors the React file's export
// list exactly; the new vocabulary also rides the crate root through the
// `pub use types::{…}` block below, the family convention (see the module's
// docs for the full ownership map and the surface law).
mod ai_draft_bridge;
pub mod native_dashboard_delete;
mod query_error_chat_prompt;
mod query_execution_risk;
pub mod server_status_trends;
pub mod theme_pack_apply;
pub mod types;

use std::collections::HashMap;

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
    filter_expression_to_conditions, flatten_parts, flatten_to_connectors, has_or_group_under_and,
    parse_filter_expression, parse_filter_for_apply, token_positions, FilterExpression,
    FilterExpressionLogic, FilterExpressionOperator, FilterExpressionValue,
    FlattenedFilterCondition, ParseFailure, ParsedFilterApplication,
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
pub use row_count_strategy::{resolve_count_strategy, CountStrategyInput};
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
// T272: the React `lib/aiQueryActions.ts` surface — the guarded context
// builder, the three action descriptors and their param helpers.
pub use ai_query_actions::{
    bound_params_from_json, build_explain_action, build_fix_sql_action,
    build_query_diagnosis_context, build_retry_action, equal_bound_params, BoundParamValue,
    BoundParams, ExplainActionDescriptor, FixSqlActionDescriptor, PromptConnectionContext,
    QueryActionBuildFailure, QueryActionBuildResult, QueryActionBuildSuccess, QueryActionError,
    QueryActionErrorCode, QueryDiagnosisContext, QueryDiagnosisContextLike, QueryDiagnosisParams,
    QueryPromptContext, RetryActionDescriptor, RetryRequest, RetryValidation,
    RetryValidationFailure, RetryValidationInput, RetryValidationSuccess,
    SanitizedConnectionContext, SanitizedJson, SqlDiff, SqlEditorDraft,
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
    BackupDumpPhase, BackupProgressPayload, ProgressLogPump, Translate, KEY_LOG_OMITTED,
    KEY_PROGRESS_OBJECT, KEY_PROGRESS_PREPARING, KEY_PROGRESS_WRITING, KEY_RESTORE_PREPARING,
    KEY_RESTORE_PROGRESS, KEY_RESTORE_SUCCESS, KEY_RESTORING, KEY_SUCCESS, MAX_PROGRESS_LOG_CHARS,
    MAX_PROGRESS_LOG_LINES,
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
pub use diff_detail::{
    cell_view, clear_all_op, diff_rows, footer_visible, format_cell, is_changed, is_empty_state,
    key_label, max_cols, next_disabled, operation_allowed, operation_badge_class, page_count,
    page_rows, prev_disabled, row_key_string, row_selectable, safe_page, select_all_op,
    server_paged, toggle_row, CellView, DataSyncOperation, DataSyncRowChange, DataSyncTableResult,
    SyncOptions, DIFF_DETAIL_DOM_GAP, PAGE_SIZE,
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
    build_endpoints_bar_config, build_execute_bar_view, can_fire, resolve_action_note, ActionNote,
    ActivePairing, CancelVariant, EndpointsBarConfig, EndpointsLayout, ExecuteBarEvent,
    ExecuteBarInput, ExecuteBarView, RunVariant, SyncPairingPath, TranslateFn, ACTION_NOTE_CLASS,
    CANCEL_TEST_ID, COMPARE_LABEL_KEY, CONTAINER_CLASS, DELETE_CLASS, ENDPOINTS_I18N_PREFIX,
    ENDPOINTS_TEST_ID_PREFIX, EXECUTE_TEST_ID, EXPERIMENTAL_HINT_KEY, EXPERIMENTAL_PAIR_KEY,
    KEY_CANCEL, KEY_DELETE_WILL_APPLY, KEY_EXECUTE, KEY_EXECUTE_UNAVAILABLE, KEY_EXECUTING,
    KEY_SELECTED_ROWS, KEY_TARGET_READ_ONLY, PATH_DIRECT_KEY, PATH_IR_KEY, PATH_TEST_ID,
    READ_ONLY_CLASS, START_DISABLED_TEST_ID, START_TEST_ID, SUPPORTED_CLASS, UNSUPPORTED_CLASS,
    USE_TRANSFER_HINT_KEY,
};
pub use data_sync_run_state::{
    DataSyncConflict, DataSyncExecutionOutcome, DataSyncExecutionResult, DataSyncRunState,
    SetAction, DATA_SYNC_RUN_STATE_GAP, DATA_SYNC_RUN_STATE_SURFACE,
};
// The T188 filter vocabulary: the aggregate (`types/index`) re-exports
// everything `types/filters.ts` declares, so the crate root carries the
// same names.
pub use data_table_bits::{
    bridge_availability, density_row_height_delta, fk_selector_label, fk_text_with_selector,
    row_height_for_density, ClipboardCellCoord, FkSelectorTranslator, FkTextKind,
    GridClipboardHandlers, DATA_TABLE_BITS_GAP, DATA_TABLE_BITS_SURFACE, DATA_TABLE_ROW_HEIGHT,
    FK_SELECTOR_PICK_FROM_KEY,
};
pub use database_types::{
    default_escape_sql_value, escape_ident, format_connection_addr, get_db_icon, get_db_label,
    get_driver_icon_map, get_driver_icon_parents, get_escape_sql_value,
    normalize_index_database_field, normalize_index_database_field_default,
    sort_db_types_by_popularity, ConnectionAddrInput, ConnectionMode, DatabaseRegistry,
    DatabaseTypeMeta, DbIconInfo, EscapeSqlValue, PopularityValue, SqlValueEscaper, SshTunnelAddr,
    DB_TYPE_POPULARITY_ORDER, DEFAULT_MAX_DATABASE_INDEX,
};
pub use dismiss_prefs::{create_dismiss_prefs, DismissPrefs, SessionLocalStorage};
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
    import_file_display_name, import_file_password_policy, ImportPasswordPolicy,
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
pub use job_state::JobState;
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
pub use schema_diff_limitations_prefs::{
    clear_schema_diff_limitations_dismissed, create_schema_diff_limitations_dismiss_prefs,
    is_schema_diff_limitations_dismissed, set_schema_diff_limitations_dismissed,
    SCHEMA_DIFF_LIMITATIONS_DISMISSED_KEY,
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
pub use settings_store::{
    authoritative_read, is_unknown_version_value_presentation, load_fence, load_fence_current,
    next_value_presentation_revision, normalize_loaded_settings, normalize_settings_language,
    parse_stored_value_presentation, persist_merge, resolve_ui_language, settings_changed,
    theme_recovery, update_settings_merge, value_presentation_fresh, LoadRecovery,
    DEFAULT_QUERY_RESULT_LIMIT, SETTINGS_CHANGED_EVENT, SETTINGS_STORE_GAP, SETTINGS_STORE_SURFACE,
    SETTINGS_THEME_STORAGE_KEY, THEME_CHANGED_EVENT, VALUE_PRESENTATION_VERSION,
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
pub use transfer_limitations_prefs::{
    clear_transfer_limitations_dismissed, create_transfer_limitations_dismiss_prefs,
    is_transfer_limitations_dismissed, set_transfer_limitations_dismissed,
    TRANSFER_LIMITATIONS_DISMISSED_KEY,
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
pub use ai_draft_bridge::{
    AiChatDraftRequest, AiChatDraftSource, ContentViewCallbacks, OpenRelationSubTab,
    AI_CHAT_DRAFT_FOCUS, AI_DRAFT_BRIDGE_GAP, AI_DRAFT_BRIDGE_SURFACE,
};
pub use query_error_chat_prompt::{
    build_native_query_error_chat_prompt, build_query_error_chat_prompt,
    send_query_error_chat_draft, QueryErrorChatContext, QueryErrorDraftInput,
    MAX_PROMPT_ERROR_LENGTH, MAX_PROMPT_SQL_LENGTH, QUERY_ERROR_CHAT_PROMPT_GAP,
    QUERY_ERROR_CHAT_PROMPT_SURFACE,
};
pub use query_execution_risk::{
    assess_classified_execution_risk, assess_execution_risk, host_guard_would_block,
    ExecutionRiskDecision, ExecutionRiskMode, HardBlockReason, HostGuardMode,
    QUERY_EXECUTION_RISK_GAP,
};

/// One foreign key: this table's columns (a compound key stays together), the
/// target table and its columns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForeignKeySpec {
    pub name: String,
    pub columns: Vec<String>,
    pub target_table: String,
    pub target_columns: Vec<String>,
}

/// Correlates optional referential actions with one ordinary structure read.
/// Unlike a bare table name, this includes the exact live attachment and catalog relation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeForeignKeyActionsRequest {
    pub generation: u32,
    pub attachment: native_navigator_objects::Attachment,
    pub target: NativeStructureTarget,
}

/// The driver's actions for exactly this delivered FK row. Absent is unknown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeForeignKeyActions {
    pub key: ForeignKeySpec,
    pub on_update: Option<String>,
    pub on_delete: Option<String>,
}

/// One column pairing of an inbound foreign key (T5): another table's
/// column that references this table's column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InboundRef {
    /// The referencing table.
    pub table: String,
    /// The referencing table's column that carries the reference.
    pub column: String,
    /// This table's column being referenced, paired with `column`.
    pub referenced_column: String,
    /// The constraint's name, as the structure view shows it.
    pub constraint: String,
}

/// One saved favorite query (T6): the desktop's `.sql`-file favorite as the
/// UI sees it. The id is the file name's stem — a ULID the host mints, a
/// rename changes the title, never the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FavoriteSpec {
    pub id: String,
    /// Owning persisted connection id ("" for an unsaved editor).
    pub connection: String,
    pub title: String,
    pub sql: String,
}

/// One parsed connection from an import file (T7), as the preview list shows
/// it. The full config stays in the host — the preview carries what the user
/// reads before confirming.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportedConnectionSpec {
    pub name: String,
    pub engine: String,
    pub address: String,
}

/// A parsed import file (T7): the format it was detected as, the connections
/// it carries, what it skipped, and the handle the host stashed the parsed
/// configs under — the confirm asks by handle, so nothing is lost between
/// the preview and the save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportPreview {
    pub handle: u64,
    pub format: String,
    pub connections: Vec<ImportedConnectionSpec>,
    pub skipped: Vec<String>,
}

/// One index of a table: its name, its columns in index order, uniqueness.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexSpec {
    pub name: String,
    pub columns: Vec<String>,
    pub unique: bool,
    pub index_type: Option<String>,
    pub primary: Option<bool>,
}

/// A catalog-scoped index operation. SQL is generated by the live driver.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeIndexChange {
    Create {
        name: String,
        columns: Vec<String>,
        unique: bool,
        method: String,
    },
    Drop {
        name: String,
    },
}

/// One pending column change: add a column, or retype one. Drafts only —
/// nothing touches the table until the port applies the SQL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ColumnDraft {
    AddColumn { name: String, sql_type: String },
    ChangeType { column: String, sql_type: String },
}

impl ColumnDraft {
    /// The ALTER TABLE statement this draft stands for. The preview shows it;
    /// nothing executes it but the port's apply.
    pub fn sql(&self, table: &str) -> String {
        match self {
            Self::AddColumn { name, sql_type } => {
                format!("ALTER TABLE {table} ADD COLUMN {name} {sql_type};")
            }
            Self::ChangeType { column, sql_type } => {
                format!("ALTER TABLE {table} ALTER COLUMN {column} TYPE {sql_type};")
            }
        }
    }
}

/// One column of a table: name, type, nullability. For lists, not editors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnSpec {
    pub name: String,
    pub sql_type: String,
    pub nullable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructureColumnDetail {
    pub name: String,
    pub default_value: Option<String>,
    pub comment: Option<String>,
    pub auto_increment: bool,
}

/// One table's structure, four reads in one answer (E1): the DDL, the
/// columns, the indexes and the foreign keys. The job twin of the four
/// synchronous catalog reads, fetched as one job so a remote driver costs
/// the frame loop one delivery, never four unbounded reads on it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct TableStructure {
    /// The driver's own DDL render; empty is the DDL view's empty state.
    pub ddl: String,
    pub columns: Vec<ColumnSpec>,
    pub column_details: Vec<StructureColumnDetail>,
    pub column_error: Option<String>,
    /// Exact declared identity from the driver; never infer from uniqueness.
    pub primary_keys: Vec<String>,
    pub indexes: Vec<IndexSpec>,
    pub primary_index_names: Vec<String>,
    pub foreign_keys: Vec<ForeignKeySpec>,
}

/// The three name layers the port reports: databases, their schemas, and the
/// tables inside each schema. Orders are the port's and stay stable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalog {
    pub databases: Vec<DatabaseNode>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatabaseNode {
    pub name: String,
    pub schemas: Vec<SchemaNode>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchemaNode {
    pub name: String,
    pub tables: Vec<String>,
    pub views: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectionProfile {
    pub id: String,
    pub name: String,
    pub engine: String,
    /// Saved hostname or IP, if present. Not a DSN or tunnel address.
    pub host: Option<String>,
}

/// Exact displayed loaded rows of a retained Workflow statement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowCsvTable {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<serde_json::Value>>,
}

/// Immutable finalized artifacts published by one query execution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativePublishedQueryResults {
    pub execution_id: String,
    pub artifact_ids: Vec<String>,
    pub truncated: bool,
}

/// A successful, retained native query result. It refers to existing published
/// data; saving this result must not reconnect or run its SQL again.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeQueryArtifact {
    pub execution_id: String,
    pub artifact_id: String,
    pub statement_index: u32,
    pub columns: Vec<String>,
    pub row_count: u32,
    pub writable_keys: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeQueryEdit {
    pub row: usize,
    pub column: String,
    pub value: serde_json::Value,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeQueryEdits {
    pub result_id: u32,
    pub execution_id: String,
    pub preview: bool,
    pub cells: Vec<NativeQueryEdit>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeQueryEditPlan {
    pub table: String,
    pub fingerprint: String,
    pub updates: Vec<(String, Vec<String>)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NativeQueryEditsOutcome {
    pub applied: usize,
    pub plan: Option<NativeQueryEditPlan>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeQueryExportRequest {
    pub source: NativeQueryArtifact,
    pub format: native_batch_export::DataFormat,
    pub columns: Vec<usize>,
    /// Original artifact row indexes. None means the complete retained result.
    pub rows: Option<Vec<usize>>,
    pub database_type: Option<String>,
}

/// One ordered statement with its own export receipt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeQueryScriptPage {
    pub page: NativeQueryPage,
    pub artifact: Option<NativeQueryArtifact>,
    pub published: Option<NativePublishedQueryResults>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeQueryDatabase {
    pub connection_id: String,
    pub database: String,
}

/// The Navigator's selected database and its live session generation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeValueSearchScope {
    pub connection_id: String,
    pub database: String,
    pub session_generation: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueryDatabaseContext {
    pub current: NativeQueryDatabase,
    pub choices: Vec<String>,
}

pub mod native_query_tool_metadata;

/// Current live editor target reported by the desktop adapter, with no
/// credentials, driver handle, or inferred schema.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeQueryToolTarget {
    pub live_generation: u32,
    pub current: NativeQueryDatabase,
    pub engine: String,
    pub connection_read_only: bool,
}

/// Safe connection test outcomes. Raw driver errors may include credentials
/// or connection strings, so they never travel in a form delivery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionProbeError {
    MissingAddress,
    InvalidAddress,
    Unavailable,
    TunnelUnavailable,
    CredentialsMustBeReentered,
    AuthenticationFailed,
    CannotConnect,
    TimedOut,
}

mod connection_draft;
pub use connection_draft::ConnectionDraft;

/// Non-secret settings returned with a saved connection's edit draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedConnectionOptions {
    pub tunnel_preset: Option<String>,
    pub port: String,
    pub clear_saved_password: bool,
    pub ssl_mode: SslMode,
    pub read_only: bool,
    pub color_tag: Option<String>,
    pub group: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub connection_id: String,
    pub tables: Vec<String>,
}

/// One sort column: ascending first, `descending` flips it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnSort {
    pub column: String,
    pub descending: bool,
}

/// One text filter: rows whose `column` contains `contains` stay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnFilter {
    pub column: String,
    pub contains: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TablePage {
    pub table: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub page: u32,
    pub page_size: u32,
    /// Rows in the whole table, not only this page. Footers page over it.
    pub total_rows: u32,
    /// The sort this page was opened with, echoed back for display.
    pub sort: Option<ColumnSort>,
    /// The filter this page was opened with, echoed back for display.
    pub filter: Option<ColumnFilter>,
    /// The table's primary-key column names, in key order (N6). The memory
    /// port's pages carry none; the live host's reads carry the driver's
    /// answer, and the grid's commit batch addresses rows by them.
    pub primary_key: Vec<String>,
    /// Why the page cannot be edited; None means writable.
    pub read_only: Option<String>,
}

/// The evidence behind the row count of an interactive native table read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeTableRowCount {
    Exact(u64),
    Estimated(u64),
    Unknown,
}

/// A native query result plus the reporting driver's type names in exact
/// column order. No names are inferred from SQL, labels, or cell strings.
/// An empty vector means there was no trustworthy header; a blank entry
/// means the attached header reported no type for that column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeQueryPage {
    pub page: TablePage,
    pub column_types: Vec<String>,
    /// Row-major SQL NULL provenance for the visible cells.
    pub null_cells: Vec<Vec<bool>>,
}

impl From<TablePage> for NativeQueryPage {
    fn from(page: TablePage) -> Self {
        Self {
            page,
            column_types: Vec::new(),
            null_cells: Vec::new(),
        }
    }
}

/// Local native page presentation provenance. Only Null and Text are
/// clipboard-eligible; BinaryPreview carries authenticated original bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeCellCopyKind {
    Unsupported,
    Null,
    Text,
    /// Typed delivered number/boolean, display only, never clipboard/edit.
    Scalar,
    BinaryPreview(std::sync::Arc<[u8]>),
}

// Bounds on the sparse, non-serialized preview payload, not on table reads.
pub const NATIVE_BINARY_PREVIEW_CELL_BYTES: usize = 4 * 1024;
pub const NATIVE_BINARY_PREVIEW_PAGE_BYTES: usize = 64 * 1024;
pub const NATIVE_BINARY_PREVIEW_PAGE_CELLS: usize = 64;

/// Statement presentation for an accepted, scoped native filtered page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeAppliedTablePlan {
    pub data_sql: String,
    pub count_sql: Option<String>,
    pub exact_count_sql: String,
    pub count_kind: NativeTablePlanCount,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeTablePlanCount {
    Exact,
    Estimated,
    Unsupported,
}

/// An interactive desktop table page; legacy and query/result pages do not
/// need a count-quality or offset-continuation channel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeTablePage {
    pub page: TablePage,
    pub applied_plan: Option<NativeAppliedTablePlan>,
    /// Exact row/column shape of the same driver page, or empty if unknown.
    pub cell_copy_kinds: Vec<Vec<NativeCellCopyKind>>,
    /// Driver-declared SQL types from the same scoped table read, in the exact
    /// order of `page.columns`. Empty means the adapter has no metadata;
    /// a blank entry means the driver did not declare a type for that column.
    pub column_types: Vec<String>,
    pub row_count: NativeTableRowCount,
    /// The read is part of a bounded offset walk, not an unpaged result or a
    /// cursor continuation. Whether another page is possible also depends on
    /// the number of rows returned.
    pub bounded_offset: bool,
}

/// The native single-SELECT publication preference. No configured limit is
/// not a guarantee of unlimited results: existing engine and transport limits
/// still apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeSelectLimit {
    pub explicit: Option<bool>,
    pub effective_rows: Option<u32>,
}

/// React `BackupDumpPhase` (`lib/backupProgress.ts:3`):
/// `'object' | 'writing' | 'done'`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BackupProgressPhase {
    #[default]
    Object,
    Writing,
    Done,
}

/// Native backup progress uses unsigned counters from the host.
pub type BackupProgress = backup_progress::BackupProgressValues<u64>;

/// One job's progress, in one piece. The port hands these out when asked;
/// the UI never streams.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgressSnapshot {
    pub job: u64,
    /// "running", "completed", "failed" or "stopped".
    pub status: String,
    pub percent: u32,
    pub log: Vec<String>,
    pub backup_progress: Option<BackupProgress>,
}

/// Identity of the live source the backup picker was opened for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeBackupSource {
    pub connection_id: String,
    pub database: String,
    pub session_generation: u32,
}

/// Saved connection details displayed in the Backup and Restore windows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupWindowProfile {
    pub connection: ConnectionProfile,
    pub database: Option<String>,
    pub group: Option<String>,
    pub pinned: bool,
}

/// The Backup window's own read-only connect result: the databases the
/// connection offered, the chosen database, and the physical identity the
/// backup job re-verifies before it writes. The session lives only in the
/// window's state; no live SQL session is shared with the main window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupWindowSession {
    pub connection_id: String,
    pub connection_name: String,
    pub databases: Vec<String>,
    pub database: String,
    pub identity: String,
}

/// The exact worksheet attachment and verified database selected for SQL file execution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceSqlFileTarget {
    pub connection_id: String,
    pub profile_revision: u64,
    pub database: String,
    pub attachment: String,
}

/// One step's run result: the step name, success, a one-line summary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowStepResult {
    pub step: String,
    pub ok: bool,
    pub summary: String,
}

/// Native asynchronous delivery: retain the compact summaries for callers that
/// use them, and preserve the engine's typed result for the workflow workspace.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeWorkflowRun {
    pub summaries: Vec<WorkflowStepResult>,
    pub report: WorkflowExecutionResult,
    pub workflow_id: String,
    /// The immutable original result, if workflow history persisted it.
    pub history_run_id: Option<String>,
}

/// One workflow: a name and its steps, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workflow {
    pub name: String,
    pub steps: Vec<String>,
}

/// The facade's display `DashboardWidget` (chart config, layout,
/// refresh, alert) lives at [`crate::dashboard_types::DashboardWidget`]:
/// this root name stays with the stub because `datazen-ui` consumes it
/// from the root in 16 files, and that crate is outside the T159 port's
/// reach — see the `dashboard_types` module docs for the ruling.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DashboardWidget {
    pub id: u64,
    pub title: String,
    pub kind: String,
}

/// Identity of a persisted native dashboard, independent of whether it
/// already contains reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeDashboardBoard {
    pub id: String,
    pub name: String,
}

/// A read-only catalog failure is not an empty catalog or an unknown board.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeDashboardCatalogError {
    Unsupported,
    Unavailable,
    InvalidCatalog,
}

/// Explicit destination for binding an already saved visible workflow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeWorkflowDashboardTarget {
    Existing { id: String },
    New { name: String },
}

/// Stable identities of one persisted workflow reference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeWorkflowDashboardBinding {
    pub board: NativeDashboardBoard,
    pub widget_id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeWorkflowDashboardBindError {
    Unsupported,
    InvalidCatalog,
    BoardNotFound,
    InvalidBoardName,
    WorkflowNotFound,
    WorkflowNotVisible,
    WorkflowStoreUnavailable,
    CaptureUnavailable,
    CatalogChanged,
    PersistFailed,
}

/// Why an exact saved dashboard widget can or cannot render in Native.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeDashboardWidgetSource {
    SavedWorkflowTable,
    RetainedQueryChart,
    PendingQueryReport,
    /// A saved SQL recipe in Table mode with no attached or executed result.
    IdleSqlTable,
    /// Saved manual SQL Chart with an explicit configuration and an admitted scalar recipe.
    IdleSqlChart,
    LegacyDefaultChart {
        native_id: u64,
    },
    MissingWorkflow,
    UnsupportedWidget,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeDashboardWidgetIdentity {
    pub id: String,
    pub title: String,
    pub workflow_id: String,
    pub source: NativeDashboardWidgetSource,
    pub captured_run_id: Option<String>,
    pub layout: native_dashboard_layout::WidgetLayout,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeDashboardCaptureError {
    Unavailable,
    PermissionDenied,
    NoLongerRetained,
    IdentityMismatch,
    NotTabular,
}

/// Widget lifetime lease, independent of the current artifact's retention.
#[derive(Clone, PartialEq, Eq)]
pub struct NativeDashboardQueryRunScope(String);
impl NativeDashboardQueryRunScope {
    #[doc(hidden)]
    pub fn from_host_revision(value: String) -> Self {
        Self(value)
    }
}
impl std::fmt::Debug for NativeDashboardQueryRunScope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NativeDashboardQueryRunScope(..)")
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeDashboardQueryRunStatus {
    Succeeded,
    SqlError,
    Timeout,
}
/// Read-only state for the live retained card. Never grants write authority.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeDashboardQueryViewState {
    Unknown,
    Ready,
    Alert,
    SqlError,
    Timeout,
}

#[derive(Clone, PartialEq, Eq)]
pub struct NativeDashboardQueryRunSummary {
    pub run_id: String,
    pub observed_at_ms: i64,
    pub status: NativeDashboardQueryRunStatus,
}
pub enum NativeDashboardQueryRunDetail {
    Table(dashboard_types::NativeWorkflowDashboardTable),
    /// Current settings for this exact card, not an immutable run snapshot.
    Chartable {
        table: dashboard_types::NativeWorkflowDashboardTable,
        current_config: ChartConfig,
        preferred_display: native_dashboard_workflow_widget::ProjectionDisplay,
    },
    SqlError,
    Timeout,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeDashboardQueryRefresh {
    pub epoch: u64,
    pub board_id: String,
    pub widget_id: String,
    pub workflow_id: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeDashboardQueryChart {
    pub preferred_display: native_dashboard_workflow_widget::ProjectionDisplay,
    pub config: ChartConfig,
    pub table: dashboard_types::NativeWorkflowDashboardTable,
    /// Exact config and artifact lease for explicit edits; absence never
    /// prevents rendering the captured chart.
    pub config_revision: Option<NativeDashboardQueryChartConfigRevision>,
}

/// Opaque host observation of one existing retained Query chart. It is not
/// proof of a new query, a refresh, or the right to mutate another widget.
#[derive(Clone, PartialEq, Eq)]
pub struct NativeDashboardQueryChartConfigRevision(String);

impl NativeDashboardQueryChartConfigRevision {
    #[doc(hidden)]
    pub fn from_host_revision(value: String) -> Self {
        Self(value)
    }
}

impl std::fmt::Debug for NativeDashboardQueryChartConfigRevision {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NativeDashboardQueryChartConfigRevision(..)")
    }
}

pub struct NativeDashboardQueryViewUpdate {
    pub board_id: String,
    pub widget_id: String,
    pub workflow_id: String,
    pub scope: NativeDashboardQueryRunScope,
    pub expected: NativeDashboardQueryChartConfigRevision,
    pub display: native_dashboard_workflow_widget::ProjectionDisplay,
}

pub struct NativeDashboardQueryChartConfigUpdate {
    pub board_id: String,
    pub widget_id: String,
    pub workflow_id: String,
    pub expected: NativeDashboardQueryChartConfigRevision,
    pub config: ChartConfig,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeDashboardQueryChartConfigOutcome {
    Updated {
        revision: NativeDashboardQueryChartConfigRevision,
    },
    Unchanged {
        revision: NativeDashboardQueryChartConfigRevision,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeDashboardQueryChartConfigUpdateError {
    Unavailable,
    Stale,
    InvalidConfig,
    PersistFailed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeDashboardReadback {
    pub board: NativeDashboardBoard,
    pub widgets: Vec<NativeDashboardWidgetIdentity>,
}

/// One object of a structure comparison: its name and whether the target
/// endpoint has an object of the same name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompareObject {
    pub name: String,
    pub present_on_target: bool,
}

/// Metadata for snippets edited through the native Settings form.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnippetMetadata {
    pub id: String,
    pub description: String,
}

/// One saved SQL snippet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snippet {
    pub name: String,
    pub sql: String,
    pub metadata: Option<SnippetMetadata>,
}

/// Editor slider bounds and the stored React default.
pub const MIN_EDITOR_FONT_SIZE: u32 = 10;
pub const MAX_EDITOR_FONT_SIZE: u32 = 24;
pub const DEFAULT_EDITOR_FONT_SIZE: u32 = settings_store::DEFAULT_EDITOR_FONT_SIZE as u32;

/// A validated built-in SQL syntax palette ID, scoped to the SQL editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SqlSyntaxTheme(&'static str);

impl SqlSyntaxTheme {
    pub const DEFAULT: Self = Self("default");

    pub fn from_id(id: &str) -> Option<Self> {
        SQL_SYNTAX_PRESETS
            .iter()
            .find(|preset| preset.id == id)
            .map(|preset| Self(preset.id))
    }

    pub const fn id(self) -> &'static str {
        self.0
    }
}

impl Default for SqlSyntaxTheme {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Two native editor font modes supported by Rune's stock mono slots.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EditorFontFamily {
    #[default]
    Bundled,
    System,
}

impl EditorFontFamily {
    pub const MODES: [Self; 2] = [Self::Bundled, Self::System];

    /// CSS-compatible strings in the existing React application preference.
    pub const fn css_family(self) -> &'static str {
        match self {
            Self::Bundled => "IBM Plex Mono, monospace",
            Self::System => "monospace",
        }
    }

    /// Do not reinterpret arbitrary React CSS strings or silently rewrite
    /// the React default. The native editor's missing/unknown fallback is bundled.
    pub fn from_css_family(value: &str) -> Option<Self> {
        Self::MODES
            .into_iter()
            .find(|mode| mode.css_family() == value.trim())
    }
}

/// Persisted identifier policy for SQL schema completions. The consumer
/// still quotes identifiers that require it in the active SQL dialect.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NativeEditorCompletionQuotePolicy {
    #[default]
    Unquoted,
    Always,
    Both,
}

impl NativeEditorCompletionQuotePolicy {
    pub const fn from_wire(value: &str) -> Option<Self> {
        match value.as_bytes() {
            b"unquoted" => Some(Self::Unquoted),
            b"always" => Some(Self::Always),
            b"both" => Some(Self::Both),
            _ => None,
        }
    }

    pub const fn as_wire(self) -> &'static str {
        match self {
            Self::Unquoted => "unquoted",
            Self::Always => "always",
            Self::Both => "both",
        }
    }
}

/// One typed settings entry. A write validates a single entry; a failure
/// leaves every entry at its old value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Setting {
    Theme {
        dark: bool,
    },
    /// React `settings.theme.mode` (`"light" | "dark" | "system"`). Kept
    /// beside `Theme` so an older install that only has `themeDark` keeps
    /// working; when both are present this one wins.
    ThemeMode {
        mode: String,
    },
    /// The optional installed Wapp theme the Native Rune palette applies.
    /// The identifier is the React-compatible `wapp:{wappId}:{themeId}`.
    ThemePack {
        pack_id: Option<String>,
    },
    BuiltinLanguage {
        locale: BuiltinLanguage,
    },
    EditorFontSize {
        points: u32,
    },
    EditorFontFamily {
        family: EditorFontFamily,
    },
    SqlSyntaxTheme {
        theme: SqlSyntaxTheme,
    },
    EditorCompletionQuotePolicy {
        policy: NativeEditorCompletionQuotePolicy,
    },
    /// Whether unqualified worksheet column completions include their
    /// relation name (`customers.customer_name`). React defaults this on.
    EditorCompletionIncludeTablePrefix {
        enabled: bool,
    },
    /// React `AppSettings.contextDir`, stored at the app settings root.
    ContextDir {
        path: String,
    },
    TablePageSize {
        rows: u32,
    },
    QueryMaxRows {
        rows: u32,
    },
    /// One layout size in integer points (L1): `key` names the resizable
    /// region (for example `navigator-width`), `value` its persisted size.
    /// Points, not floats: the entry stays `Eq` and the file stays readable,
    /// and every React-side layout number is an integer anyway.
    Layout {
        key: String,
        value: u32,
    },
}

/// Built-in locale supported by the native and shared Rune views.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BuiltinLanguage {
    #[default]
    SimplifiedChinese,
    English,
}

impl BuiltinLanguage {
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "zh-CN" => Some(Self::SimplifiedChinese),
            "en" => Some(Self::English),
            _ => None,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::SimplifiedChinese => "zh-CN",
            Self::English => "en",
        }
    }
}

impl Setting {
    /// The product's validation rules, shared by both ports (L1): the same
    /// sentences the memory port has always answered, so a rejection reads
    /// the same wherever it surfaces.
    pub fn validate(&self) -> Result<(), String> {
        match self {
            Setting::Theme { .. }
            | Setting::BuiltinLanguage { .. }
            | Setting::SqlSyntaxTheme { .. }
            | Setting::EditorFontFamily { .. }
            | Setting::EditorCompletionQuotePolicy { .. }
            | Setting::EditorCompletionIncludeTablePrefix { .. } => Ok(()),
            Setting::ContextDir { path } if path.len() <= 4096 => Ok(()),
            Setting::ContextDir { .. } => Err("context directory path is too long".into()),
            Setting::ThemeMode { mode } if matches!(mode.as_str(), "light" | "dark" | "system") => {
                Ok(())
            }
            Setting::ThemeMode { mode } => Err(format!("unsupported theme mode: {mode}")),
            Setting::ThemePack { pack_id: None } => Ok(()),
            Setting::ThemePack {
                pack_id: Some(pack_id),
            } if pack_id.len() <= 256
                && parse_wapp_theme_pack_id(Some(pack_id.as_str())).is_some() =>
            {
                Ok(())
            }
            Setting::ThemePack { .. } => Err("unsupported theme pack id".into()),
            Setting::EditorFontSize { points } => {
                if !(MIN_EDITOR_FONT_SIZE..=MAX_EDITOR_FONT_SIZE).contains(points) {
                    return Err(format!(
                        "editor font size must be {MIN_EDITOR_FONT_SIZE}..={MAX_EDITOR_FONT_SIZE}, got {points}"
                    ));
                }
                Ok(())
            }
            Setting::TablePageSize { rows } => {
                if *rows == 0 || *rows > 500 {
                    return Err(format!("table page size must be 1..=500, got {rows}"));
                }
                Ok(())
            }
            Setting::QueryMaxRows { rows } => {
                if *rows == 0 || *rows > 10_000 {
                    return Err(format!("query max rows must be 1..=10000, got {rows}"));
                }
                Ok(())
            }
            Setting::Layout { key, value } => {
                if !valid_layout_key(key) {
                    return Err(format!(
                        "layout key must be lowercase letters, digits or hyphens, got {key:?}"
                    ));
                }
                if *value == 0 || *value > 10_000 {
                    return Err(format!("layout size must be 1..=10000, got {value}"));
                }
                Ok(())
            }
        }
    }
}

/// A layout key is a short lowercase identifier: it names one resizable
/// region and lands in the settings file verbatim.
fn valid_layout_key(key: &str) -> bool {
    let mut chars = key.chars();
    match chars.next() {
        Some(first) if first.is_ascii_lowercase() => {}
        _ => return false,
    }
    key.len() <= 48
        && key
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Reads and writes settings, one entry at a time.
pub trait SettingsApi {
    fn read_settings(&self) -> Vec<Setting>;
    /// Validate and store one entry. An invalid value is rejected and changes
    /// nothing, including the other entries.
    fn write_setting(&mut self, setting: Setting) -> Result<(), String>;
}

/// The path-scoped fields owned by Native's Data Browsing value-presentation
/// editor. `None` means that path was not edited; host writers merge these
/// fields into the fresh settings document and preserve every other path.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeValuePresentationUpdate {
    pub timestamp_renderer: Option<NativeTimestampRendererUpdate>,
    pub rules: Option<Vec<serde_json::Value>>,
    pub column_override: Option<NativeColumnPresentationOverrideUpdate>,
}

/// The global timestamp renderer's enabled flag and opaque contribution
/// options. The UI validates the config; the settings host stores it without
/// interpreting contribution-specific options.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeTimestampRendererUpdate {
    pub enabled: bool,
    pub options: serde_json::Value,
}

/// A single table-column override update. The host merges this path into the
/// freshly read settings value so saving one column cannot overwrite another
/// window's renderer, rules, or different column overrides. `None` clears the
/// key (the persisted representation of Inherit).
#[derive(Clone, Debug, PartialEq)]
pub struct NativeColumnPresentationOverrideUpdate {
    pub connection_id: String,
    pub database: Option<String>,
    pub namespace: Option<String>,
    pub table: String,
    pub column: String,
    pub override_value: Option<serde_json::Value>,
}

/// Runs SQL against the workspace. The memory implementation answers a few
/// fixed statements; unknown SQL is an error that changes no state.
pub trait QueryApi {
    fn execute(&mut self, sql: &str) -> Result<TablePage, String>;
}

/// The fixed error an unwired desktop adapter answers with. The UI displays
/// this sentence verbatim next to the data it falls back to.
pub const DESKTOP_NOT_IMPLEMENTED: &str = "not implemented in the desktop adapter yet";

/// Display-only data: neither a package path nor an installation capability.
pub struct ReviewedWapp {
    /// Opaque receipt for the exact package snapshot the host reviewed.
    pub pick_token: String,
    pub label: String,
    pub name: String,
    pub version: String,
    pub description: Option<String>,
    pub author: Option<String>,
    pub permissions: Vec<String>,
}

pub struct WappReviewDelivery {
    pub epoch: u64,
    pub preview: Option<ReviewedWapp>,
}

/// An installed Workspace App list from one adapter/profile. The view only
/// accepts the latest requested generation.
pub struct WappListDelivery {
    pub generation: u32,
    pub result: Result<Vec<types::wapp::WappSummary>, WappListError>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WappListError {
    Unavailable,
    Unreadable,
}

/// Bounded choices consumed by the mounted worksheet New Query action.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NativeNewQueryShortcut {
    #[default]
    ModN,
    ModShiftF9,
}

impl NativeNewQueryShortcut {
    pub const OPTIONS: [Self; 2] = [Self::ModN, Self::ModShiftF9];

    pub const fn wire(self) -> &'static str {
        match self {
            Self::ModN => "Mod-n",
            Self::ModShiftF9 => "Mod-Shift-F9",
        }
    }

    pub fn from_wire(value: &str) -> Option<Self> {
        Self::OPTIONS
            .into_iter()
            .find(|binding| binding.wire().eq_ignore_ascii_case(value.trim()))
    }
}

/// Validate the actual POSIX picker spelling before Path components can
/// normalize a trailing slash or '/.'. The chosen leaf must not be rewritten.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn is_owned_binary_picker_destination(path: &std::path::Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Some(rest) = path.as_os_str().as_bytes().strip_prefix(b"/") else {
        return false;
    };
    rest.split(|byte| *byte == b'/')
        .all(|part| !part.is_empty() && part != b"." && part != b".." && !part.contains(&0))
}

/// Outcome of one explicitly chosen bounded binary export.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeBinaryFileSaveOutcome {
    Saved,
    NotPublished,
    PublishedDurabilityUnknown,
}

/// The file suffix is part of the confirmed local ER export intent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeErExportFormat {
    Svg,
    Png,
}
impl NativeErExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Svg => "svg",
            Self::Png => "png",
        }
    }

    pub fn allows_destination(self, path: &std::path::Path) -> bool {
        path.is_absolute()
            && path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case(self.extension()))
    }

    pub fn allows_bytes(self, body: &[u8]) -> bool {
        match self {
            Self::Svg => {
                body.len() <= 2 * 1024 * 1024
                    && body.starts_with(b"<svg xmlns=\"http://www.w3.org/2000/svg\"")
                    && body.ends_with(b"</svg>")
            }
            Self::Png => body.len() <= 36 * 1024 * 1024 && body.starts_with(b"\x89PNG\r\n\x1a\n"),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeKvStringSearchOwner {
    pub connection_id: String,
    pub session_generation: u32,
    pub db_index: u32,
    pub pane_id: String,
    pub view_epoch: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NativeKvStringSearchAction {
    Attach,
    Retire,
    Start { query: String },
    Next { lease: u64 },
    Cancel { lease: Option<u64> },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeKvSearchRequest<A> {
    pub owner: NativeKvStringSearchOwner,
    pub request_id: u64,
    pub action: A,
}

pub type NativeKvStringSearchRequest = NativeKvSearchRequest<NativeKvStringSearchAction>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeKvStringSearchHit {
    pub key: String,
    pub preview: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeKvStringSearchOutcome {
    More,
    Complete,
    Limit,
    Cancelled,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeKvSearchBatch<H> {
    pub lease: u64,
    pub scanned_keys: u64,
    pub outcome: NativeKvStringSearchOutcome,
    pub hits: Vec<H>,
}

pub type NativeKvStringSearchBatch = NativeKvSearchBatch<NativeKvStringSearchHit>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NativeKvStringSearchReply {
    Attached,
    Retired,
    Cancelled,
    Batch(NativeKvStringSearchBatch),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NativeKvStringSearchError {
    Busy,
    Stale,
    Unavailable,
    Invalid,
    PermissionDenied,
    /// No safe proof of Redis task retirement; reconnect to obtain a new physical session.
    Quarantined {
        permission_denied: bool,
    },
    Failed(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeKvSearchDelivery<A, R> {
    pub request: NativeKvSearchRequest<A>,
    pub result: Result<R, NativeKvStringSearchError>,
}

pub type NativeKvStringSearchDelivery =
    NativeKvSearchDelivery<NativeKvStringSearchAction, NativeKvStringSearchReply>;

/// Left-rail All and String share the connection-owned physical scan slot.
pub type NativeKvAllSearchRequest = NativeKvSearchRequest<NativeKvAllSearchAction>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NativeKvAllSearchAction {
    Start { query: String },
    Next { lease: u64 },
    Cancel { target: NativeKvAllSearchTarget },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeKvAllSearchTarget {
    Lease(u64),
    PendingStart { request_id: u64 },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub enum NativeKvAllMatchOrigin {
    Key,
    StringValue,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeKvAllSearchHit {
    pub key: String,
    pub origin: NativeKvAllMatchOrigin,
    pub preview: String,
}

pub type NativeKvAllSearchBatch = NativeKvSearchBatch<NativeKvAllSearchHit>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NativeKvAllSearchReply {
    Batch(NativeKvAllSearchBatch),
    Cancelled,
}

pub type NativeKvAllSearchDelivery =
    NativeKvSearchDelivery<NativeKvAllSearchAction, NativeKvAllSearchReply>;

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
/// Immutable capability text for a Native driver settings contribution.
/// It describes availability, not the current or default preference value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeDriverSettingsOption {
    pub value: &'static str,
    pub label_key: &'static str,
}

/// A string setting represented by an allowlisted choice rather than free text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeDriverSettingsChoice {
    pub setting_key: &'static str,
    pub default_value: &'static str,
    pub options: &'static [NativeDriverSettingsOption],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeDriverSettingsCapability {
    pub label_key: &'static str,
    pub status_key: &'static str,
    /// Present when this contribution exposes a typed boolean preference.
    pub boolean_setting_key: Option<&'static str>,
    /// A string preference with a finite list of accepted values. When both
    /// typed fields are `None`, the row is informational and read-only.
    pub choice: Option<NativeDriverSettingsChoice>,
}

/// Committed foreign-key prediction preference for one native settings owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeFkPrediction {
    pub enabled: bool,
    /// Opaque per-owner token replaced after each successful change.
    pub revision: u128,
}

/// One declared settings section for a driver admitted by this build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeDriverSettingsContribution {
    pub driver_id: &'static str,
    pub label: &'static str,
    pub entries: &'static [NativeDriverSettingsCapability],
}

/// Private native Settings-entry witness payload; deliberately no profile
/// path, revisions, or authority tokens cross the adapter boundary.
#[doc(hidden)]
pub struct NativeGeneralLocaleEntryDelivery {
    pub generation: u64,
    pub builtin: BuiltinLanguage,
    pub custom: Option<std::sync::Arc<LanguagePackMessages>>,
}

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
pub use ports::DesktopAdapter;

mod adapter_messages;
pub use adapter_messages::{
    AdapterDelivery, AdapterJob, NativeChartExportOwner, NativeQueryBlockReason,
    QueryExecutionStats,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GlobalQueryHistoryEpoch(pub u64);

/// Read-only global history at the Connections landing page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlobalQueryHistoryRequest {
    pub connection_id: Option<String>,
    pub database: Option<String>,
    pub schema: Option<String>,
    pub search: String,
    pub range_days: Option<u32>,
    pub order: GlobalQueryHistoryOrder,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlobalQueryHistoryOrder {
    Recent,
    Oldest,
    Slowest,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlobalQueryHistoryEntry {
    pub connection_id: String,
    pub record: QueryHistoryRecord,
    pub schema: Option<String>,
    pub execution_time_ms: u64,
    pub rows_affected: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlobalQueryHistoryPage {
    pub entries: Vec<GlobalQueryHistoryEntry>,
    pub total: u64,
}

/// A connection-scoped page of the native host's persisted SQL history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueryHistorySnapshot {
    /// Active logical database for the requested connection, not the file path.
    pub current_database: Option<String>,
    pub entries: Vec<ToolbarQueryHistoryEntry>,
    pub total: u64,
}

/// Additional persisted metadata for the connection-scoped toolbar only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolbarQueryHistoryEntry {
    pub record: QueryHistoryRecord,
    pub execution_time_ms: u64,
    pub rows_affected: Option<u64>,
}

pub const TOOLBAR_QUERY_HISTORY_SEARCH_MAX_BYTES: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolbarQueryHistoryScope {
    Current,
    All,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ToolbarQueryHistorySearchRequest {
    pub connection_id: String,
    pub scope: ToolbarQueryHistoryScope,
    /// The editor's logical selected database, not a path or a driver command.
    /// None lets the matching worker session supply its current database.
    pub selected_database: Option<String>,
    pub search: String,
}

// AdapterJob has a Debug implementation; don't let generic diagnostics print
// the search text, profile ID or database selection through it.
impl std::fmt::Debug for ToolbarQueryHistorySearchRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolbarQueryHistorySearchRequest")
            .field("scope", &self.scope)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolbarQueryHistoryEffectiveScope {
    Current(String),
    All,
    AllBecauseCurrentAbsent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolbarQueryHistoryGroup {
    /// None is the unknown bucket after existing label normalization.
    pub database: Option<String>,
    pub total: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolbarQueryHistorySearchPage {
    pub effective_scope: ToolbarQueryHistoryEffectiveScope,
    /// Unfiltered connection inventory, newest group first.
    pub groups: Vec<ToolbarQueryHistoryGroup>,
    pub connection_total: u64,
    /// Matches in the effective scope before the page cap.
    pub matched_total: u64,
    pub entries: Vec<ToolbarQueryHistoryEntry>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolbarQueryHistorySearchError {
    InvalidSearch,
    SessionChanged,
    Unavailable,
}

/// Narrow live ownership receipt. Debug intentionally excludes the connection
/// identifier and the opaque attachment token.
#[derive(Clone, PartialEq, Eq)]
pub struct ToolbarFavoritesOwner {
    pub connection_id: String,
    pub session_generation: u32,
    pub attachment_token: String,
}

impl std::fmt::Debug for ToolbarFavoritesOwner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolbarFavoritesOwner")
            .field("session_generation", &self.session_generation)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ToolbarFavoriteRow {
    pub favorite: FavoriteSpec,
    pub artifact: [u8; 32],
    pub version: [u8; 32],
}

#[derive(Clone, PartialEq, Eq)]
pub struct ToolbarFavoritesSnapshot {
    pub owner: ToolbarFavoritesOwner,
    pub root_instance: [u8; 32],
    pub rows: Vec<ToolbarFavoriteRow>,
}

impl std::fmt::Debug for ToolbarFavoritesSnapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolbarFavoritesSnapshot")
            .field("rows", &self.rows.len())
            .finish_non_exhaustive()
    }
}

/// Failures do not certify identity of a previous snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolbarFavoritesError {
    Unavailable,
    Invalid,
    Bounds,
    Changed,
    SessionChanged,
    RootChanged,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueryHistoryRecord {
    pub id: String,
    pub database: Option<String>,
    pub executed_at: String,
    pub sql: String,
    pub success: bool,
    pub error_message: Option<String>,
}

/// One (table, column) a value search found the value in (T4): how many
/// rows of the column match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValueSearchHit {
    pub table: String,
    pub column: String,
    pub matches: u64,
}

/// The grid's staged edits as one commit batch (N6): the rows the page
/// showed, addressed by the table's primary key, with the original values
/// the page loaded — the same model the React grid commits through, so a
/// row that changed underneath is a stale original, not a silent overwrite.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellEditBatch {
    pub table: String,
    /// The page the rows are numbered on, echoed so the host can name the
    /// read the batch belongs to.
    pub page: u32,
    pub page_size: u32,
    pub sort: Option<ColumnSort>,
    pub filter: Option<ColumnFilter>,
    pub rows: Vec<RowEdit>,
}

/// Identity of the exact plan confirmed by the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellEditReview {
    pub fingerprint: String,
    pub config_revision: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellEditPreview {
    pub review: CellEditReview,
    pub plan_fingerprint: String,
    pub updates: Vec<(String, Vec<String>)>,
    pub deletes: Vec<(String, Vec<String>)>,
    pub warnings: Vec<(String, String)>,
}

/// An exact binary replacement captured from a native file selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BinaryCellEdit {
    pub column: String,
    pub original: BinaryCellOriginal,
    pub replacement: std::sync::Arc<[u8]>,
}

/// Exact original bytes are only retained for the bounded grid preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BinaryCellOriginal {
    Null,
    Bytes(std::sync::Arc<[u8]>),
    Unavailable,
}

/// File types accepted by the binary-cell picker.
pub const NATIVE_BINARY_CELL_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "bmp", "webp", "svg", "ico", "pdf", "bin", "dat", "txt", "json",
    "xml", "md", "sql", "zip", "gz",
];

/// Maximum payload read from a file selected for a single binary cell.
pub const NATIVE_BINARY_CELL_FILE_BYTES: usize = 16 * 1024 * 1024;

/// One edited row of the loaded page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowEdit {
    /// The row's index on the loaded page.
    pub index: u32,
    /// The row's primary-key values, PK column name → the value the page
    /// showed. Empty only when the table has no primary key — a commit the
    /// host will refuse.
    pub identity: Vec<(String, String)>,
    /// The changed columns: (column, the original value the page showed, the
    /// staged value). `None` is SQL NULL; an empty string is `Some("")`.
    pub changes: Vec<(String, Option<String>, Option<String>)>,
    /// Original row values for a staged deletion. A delete carries no column writes.
    pub delete_originals: Option<Vec<(String, Option<String>)>>,
    pub binary_changes: Vec<BinaryCellEdit>,
}

/// The stand-in adapter while no desktop use case is wired: every method
/// answers the same fixed error.
pub struct UnimplementedAdapter;

crate::default_desktop_ports!(UnimplementedAdapter);

impl crate::ports::ConnectionPort for UnimplementedAdapter {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl crate::ports::TablePort for UnimplementedAdapter {
    fn read_table_page(
        &mut self,
        _table: &str,
        _page: u32,
        _page_size: u32,
        _sort: Option<&ColumnSort>,
        _filter: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }

    fn commit_cells(
        &mut self,
        _table: &str,
        _edits: &[(u32, String, String)],
    ) -> Result<u32, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl DesktopAdapter for UnimplementedAdapter {}

pub trait WorkspaceApi {
    fn connections(&self) -> &[ConnectionProfile];
    fn session(&self) -> Option<&Session>;
    fn catalog(&self) -> Catalog;
    /// The table's DDL as one string the page shows verbatim. An empty string
    /// means the port cannot produce DDL; an unknown table is an error.
    fn table_ddl(&self, table: &str) -> Result<String, String>;
    /// The table's columns: one entry per column, in the table's order.
    fn table_columns(&self, table: &str) -> Result<Vec<ColumnSpec>, String>;
    /// The table's indexes; a compound index keeps its column order.
    fn table_indexes(&self, table: &str) -> Result<Vec<IndexSpec>, String>;
    /// The table's foreign keys; a compound key is not split.
    fn table_foreign_keys(&self, table: &str) -> Result<Vec<ForeignKeySpec>, String>;
    /// Save a connection from the form: name, engine, address. It goes into
    /// the port only, never the system keychain. A missing address is refused.
    fn save_connection(&mut self, draft: &ConnectionDraft) -> Result<(), String>;
    /// The saved SQL snippets.
    fn snippets(&self) -> Vec<Snippet>;
    /// Create a snippet; an existing name is refused.
    fn save_snippet(&mut self, name: &str, sql: &str) -> Result<(), String>;
    /// Change a snippet's SQL; an unknown name is refused.
    fn update_snippet(&mut self, name: &str, sql: &str) -> Result<(), String>;
    /// Delete a snippet; an unknown name is refused.
    fn delete_snippet(&mut self, name: &str) -> Result<(), String>;
    /// Start an export job for a format and a range. A missing range gets no
    /// job at all.
    fn start_export(&mut self, format: &str, range: &str) -> Result<u64, String>;
    /// One job's progress snapshot, if the job exists. The memory port
    /// advances the job one step per read.
    fn job_progress(&mut self, job: u64) -> Option<ProgressSnapshot>;
    /// Start a backup of the connected database.
    fn start_backup(&mut self) -> Result<u64, String>;
    /// D1: the two endpoints of a sync. Unknown endpoints, or the same endpoint
    /// twice, are refused.
    fn sync_endpoints(&mut self, source: &str, target: &str) -> Result<(), String>;
    /// The tables a connection can see, without opening a session.
    fn connection_tables(&self, connection: &str) -> Vec<String>;
    /// D4: a read-only preview page of one table, as the sync would copy it.
    fn sync_preview(&mut self, source: &str, table: &str) -> Result<TablePage, String>;
    /// D5: run the sync as a job. No tables selected, no job.
    fn run_sync(&mut self, source: &str, target: &str, tables: &[String]) -> Result<u64, String>;
    /// D6: the source's objects, marked when the target has the same name.
    fn compare_objects(&self, source: &str, target: &str) -> Result<Vec<CompareObject>, String>;
    /// D7: the plan as text — one statement per object the target lacks.
    /// An empty string means no differences.
    fn compare_plan(&self, source: &str, target: &str) -> Result<String, String>;
    /// D8: run the plan as a job. An empty plan has nothing to apply; the
    /// replica cannot create analytics tables, so that plan's job fails and
    /// the difference stays.
    fn run_compare_plan(&mut self, plan: &str) -> Result<u64, String>;
    /// D10: run the transfer as a job. No pairs, no job.
    fn run_transfer(&mut self, pairs: &[(String, String)]) -> Result<u64, String>;
    /// W1: the dashboard's widgets.
    fn dashboard_widgets(&self) -> Vec<DashboardWidget>;
    /// W2: save a widget (a title and its query text); an empty title is
    /// refused. Returns the widget's id.
    fn save_dashboard_widget(&mut self, title: &str, query: &str) -> Result<u64, String>;
    /// W2: the widget's chart data: labeled integers from the port.
    fn widget_bars(&self, id: u64) -> Result<Vec<(String, u32)>, String>;
    /// W4: the workflows, sorted by name.
    fn workflows(&self) -> Vec<Workflow>;
    /// W5: save a workflow by name (an edit replaces the stored steps).
    fn save_workflow(&mut self, name: &str, steps: &[String]) -> Result<(), String>;
    /// W7: run a workflow; every step reports name, success and one summary
    /// line. The memory port fails steps that apply anything.
    fn run_workflow(&mut self, name: &str) -> Result<Vec<WorkflowStepResult>, String>;
    /// Stop a running job. A stopped job reports "stopped" from then on.
    fn stop_job(&mut self, job: u64) -> Result<(), String>;
    /// Apply a DDL script to the table. The port records what it applied; a
    /// failure changes nothing.
    fn apply_ddl(&mut self, table: &str, sql: &str) -> Result<(), String>;
    /// The DDL scripts this port has applied, in order.
    fn applied_ddl(&self) -> Vec<String>;
    fn connect(&mut self, id: &str) -> Result<(), String>;
    fn disconnect(&mut self);
    fn open_table(
        &mut self,
        table: &str,
        page: u32,
        page_size: u32,
        sort: Option<&ColumnSort>,
        filter: Option<&ColumnFilter>,
    ) -> Result<TablePage, String>;
    fn stage_cell(&mut self, row: u32, column: &str, value: String) -> Result<(), String>;
    /// Open a read-only query result page. While it is open, staging is rejected.
    fn open_result(&mut self, columns: Vec<String>, rows: Vec<Vec<String>>) -> TablePage;
    /// Apply every staged edit to the stored rows and report how many landed.
    fn commit_staged(&mut self) -> Result<u32, String>;
    /// Drop every staged edit; the stored rows keep their values.
    fn rollback_staged(&mut self);
}

mod memory_workspace;
pub use memory_workspace::{MemoryTableDraft, MemoryWorkspace};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::{
        ConnectionPort, DashboardEditorPort, DashboardPort, TablePort, WorkflowPort,
    };

    #[test]
    fn connect_open_and_stage_round_trip() {
        let mut workspace = MemoryWorkspace::new();
        assert!(workspace.connect("missing").is_err());
        workspace.connect("local").unwrap();
        let page = workspace
            .open_table("customers", 0, 25, None, None)
            .unwrap();
        assert_eq!(page.columns[1], "name");
        assert_eq!(page.rows[0][1], "customer-0");
        workspace.stage_cell(0, "name", "alice".into()).unwrap();
        let again = workspace
            .open_table("customers", 0, 25, None, None)
            .unwrap();
        assert_eq!(again.rows[0][1], "alice");
    }

    #[test]
    fn the_second_page_is_not_the_first_page() {
        let mut workspace = MemoryWorkspace::new();
        workspace.connect("local").unwrap();
        let first = workspace
            .open_table("customers", 0, 25, None, None)
            .unwrap();
        let second = workspace
            .open_table("customers", 1, 25, None, None)
            .unwrap();
        assert_eq!(first.rows.len(), 25);
        assert_eq!(second.rows.len(), 15);
        assert_eq!(first.rows[0][0], "0");
        assert_eq!(second.rows[0][0], "25");
        assert_eq!(first.page, 0);
        assert_eq!(second.page, 1);
        assert_eq!(second.total_rows, 40);
        assert_ne!(first.rows[0], second.rows[0]);
    }

    #[test]
    fn an_out_of_range_page_clamps_to_the_last_page() {
        let mut workspace = MemoryWorkspace::new();
        workspace.connect("local").unwrap();
        let page = workspace
            .open_table("customers", 99, 25, None, None)
            .unwrap();
        assert_eq!(page.page, 1);
        assert_eq!(page.rows.len(), 15);
    }

    #[test]
    fn sorting_orders_the_page_over_the_whole_table() {
        let mut workspace = MemoryWorkspace::new();
        workspace.connect("local").unwrap();
        let ascending = ColumnSort {
            column: "name".into(),
            descending: false,
        };
        let page = workspace
            .open_table("customers", 0, 25, Some(&ascending), None)
            .unwrap();
        assert_eq!(page.rows[0][1], "customer-0");
        assert_eq!(
            page.rows[2][1], "customer-10",
            "lexicographic ascending order"
        );
        assert_eq!(page.sort, Some(ascending.clone()));

        let descending = ColumnSort {
            column: "name".into(),
            descending: true,
        };
        let page = workspace
            .open_table("customers", 0, 25, Some(&descending), None)
            .unwrap();
        assert_eq!(
            page.rows[0][1], "customer-9",
            "descending starts at the lexicographic max"
        );
        assert_eq!(page.rows[6][1], "customer-39");
        assert_eq!(page.rows.len(), 25);
    }

    #[test]
    fn sorting_by_an_unknown_column_is_an_error() {
        let mut workspace = MemoryWorkspace::new();
        workspace.connect("local").unwrap();
        let sort = ColumnSort {
            column: "missing".into(),
            descending: false,
        };
        assert!(workspace
            .open_table("customers", 0, 25, Some(&sort), None)
            .is_err());
    }

    #[test]
    fn a_filter_narrows_the_page_and_the_total() {
        let mut workspace = MemoryWorkspace::new();
        workspace.connect("local").unwrap();
        let filter = ColumnFilter {
            column: "name".into(),
            contains: "customer-3".into(),
        };
        let page = workspace
            .open_table("customers", 0, 25, None, Some(&filter))
            .unwrap();
        assert_eq!(page.rows.len(), 11, "customer-3 itself and customer-30..39");
        assert_eq!(page.total_rows, 11);
        assert!(page.rows.iter().all(|row| row[1].contains("customer-3")));
        assert_eq!(page.filter, Some(filter));
    }

    #[test]
    fn a_filter_with_sort_pages_over_the_matching_rows() {
        let mut workspace = MemoryWorkspace::new();
        workspace.connect("local").unwrap();
        let filter = ColumnFilter {
            column: "name".into(),
            contains: "customer-3".into(),
        };
        let sort = ColumnSort {
            column: "name".into(),
            descending: true,
        };
        let page = workspace
            .open_table("customers", 0, 25, Some(&sort), Some(&filter))
            .unwrap();
        assert_eq!(page.rows.len(), 11);
        assert_eq!(
            page.rows[0][1], "customer-39",
            "descending over the filtered set"
        );
        assert_eq!(page.rows[10][1], "customer-3");
    }

    #[test]
    fn filtering_an_unknown_column_is_an_error() {
        let mut workspace = MemoryWorkspace::new();
        workspace.connect("local").unwrap();
        let filter = ColumnFilter {
            column: "missing".into(),
            contains: "x".into(),
        };
        assert!(workspace
            .open_table("customers", 0, 25, None, Some(&filter))
            .is_err());
    }

    #[test]
    fn rollback_restores_the_original_value() {
        let mut workspace = MemoryWorkspace::new();
        workspace.connect("local").unwrap();
        workspace
            .open_table("customers", 0, 25, None, None)
            .unwrap();
        workspace.stage_cell(0, "name", "staged".into()).unwrap();
        let page = workspace
            .open_table("customers", 0, 25, None, None)
            .unwrap();
        assert_eq!(page.rows[0][1], "staged", "staged values show on the page");
        workspace.rollback_staged();
        let page = workspace
            .open_table("customers", 0, 25, None, None)
            .unwrap();
        assert_eq!(page.rows[0][1], "customer-0");
    }

    #[test]
    fn commit_keeps_the_new_value_after_reopening() {
        let mut workspace = MemoryWorkspace::new();
        workspace.connect("local").unwrap();
        workspace
            .open_table("customers", 0, 25, None, None)
            .unwrap();
        workspace.stage_cell(0, "name", "kept".into()).unwrap();
        assert_eq!(workspace.commit_staged().unwrap(), 1);
        let page = workspace
            .open_table("customers", 0, 25, None, None)
            .unwrap();
        assert_eq!(page.rows[0][1], "kept");
        workspace.rollback_staged();
        let page = workspace
            .open_table("customers", 0, 25, None, None)
            .unwrap();
        assert_eq!(page.rows[0][1], "kept", "rollback cannot undo a commit");
    }

    #[test]
    fn staged_values_follow_their_row_through_sorting() {
        let mut workspace = MemoryWorkspace::new();
        workspace.connect("local").unwrap();
        workspace
            .open_table("customers", 0, 25, None, None)
            .unwrap();
        workspace.stage_cell(0, "name", "aaa-first".into()).unwrap();
        let sort = ColumnSort {
            column: "name".into(),
            descending: false,
        };
        let page = workspace
            .open_table("customers", 0, 25, Some(&sort), None)
            .unwrap();
        assert_eq!(
            page.rows[0][1], "aaa-first",
            "the staged name sorts with its row"
        );
    }

    #[test]
    fn open_result_is_read_only_and_blocks_staging() {
        let mut workspace = MemoryWorkspace::new();
        workspace.connect("local").unwrap();
        workspace
            .open_table("customers", 0, 25, None, None)
            .unwrap();
        let page = workspace.open_result(
            vec!["a".into(), "b".into()],
            vec![vec!["1".into(), "2".into()], vec!["3".into(), "4".into()]],
        );
        assert_eq!(page.table, "result");
        assert_eq!(page.total_rows, 2);
        assert_eq!(page.read_only.as_deref(), Some("query result"));
        assert!(
            workspace.stage_cell(0, "name", "x".into()).is_err(),
            "staging while a result is open is rejected"
        );

        workspace
            .open_table("customers", 0, 25, None, None)
            .unwrap();
        workspace.stage_cell(0, "name", "x".into()).unwrap();
        assert_eq!(
            workspace
                .open_table("customers", 0, 25, None, None)
                .unwrap()
                .rows[0][1],
            "x",
            "reopening a table releases the result lock"
        );
    }

    #[test]
    fn execute_answers_fixed_sql_with_a_page() {
        let mut workspace = MemoryWorkspace::new();
        workspace.connect("local").unwrap();
        let page = workspace.execute("select 1").unwrap();
        assert_eq!(page.table, "result");
        assert_eq!(page.columns, vec!["1".to_owned()]);
        assert_eq!(page.rows, vec![vec!["1".to_owned()]]);
        assert_eq!(page.read_only.as_deref(), Some("query result"));

        let page = workspace.execute("SELECT  *  FROM customers;").unwrap();
        assert_eq!(page.columns[1], "name");
        assert_eq!(
            page.rows.len(),
            40,
            "under the 100-row cap the whole table returns"
        );
        assert_eq!(page.rows[0][1], "customer-0");

        workspace
            .write_setting(Setting::QueryMaxRows { rows: 10 })
            .unwrap();
        let page = workspace.execute("select * from customers").unwrap();
        assert_eq!(page.rows.len(), 10, "the query cap comes from the setting");
    }

    #[test]
    fn unknown_sql_is_an_error_and_changes_nothing() {
        let mut workspace = MemoryWorkspace::new();
        workspace.connect("local").unwrap();
        workspace
            .open_table("customers", 0, 25, None, None)
            .unwrap();
        workspace.stage_cell(0, "name", "staged".into()).unwrap();
        let before = workspace
            .open_table("customers", 0, 25, None, None)
            .unwrap();

        assert!(workspace.execute("drop table customers").is_err());
        assert!(workspace.execute("").is_err());

        let after = workspace
            .open_table("customers", 0, 25, None, None)
            .unwrap();
        assert_eq!(
            after.rows, before.rows,
            "the table and its staged values are untouched"
        );
        workspace.stage_cell(1, "name", "more".into()).unwrap();
        let page = workspace
            .open_table("customers", 0, 25, None, None)
            .unwrap();
        assert_eq!(
            page.rows[1][1], "more",
            "staging still works after failed executes"
        );
    }

    #[test]
    fn execute_without_a_session_is_an_error() {
        let mut workspace = MemoryWorkspace::new();
        assert!(workspace.execute("select 1").is_err());
    }

    #[test]
    fn the_catalog_reports_three_levels_in_a_stable_order() {
        let mut workspace = MemoryWorkspace::new();
        assert!(
            workspace.catalog().databases.is_empty(),
            "no session, no catalog"
        );
        workspace.connect("local").unwrap();
        let catalog = workspace.catalog();
        assert_eq!(catalog.databases.len(), 1);
        assert_eq!(catalog.databases[0].name, "local");
        let schemas = &catalog.databases[0].schemas;
        assert_eq!(schemas.len(), 2, "two schemas");
        assert_eq!(schemas[0].name, "public");
        assert_eq!(schemas[0].tables, vec!["customers", "orders"]);
        assert_eq!(schemas[1].name, "analytics");
        assert_eq!(schemas[1].tables, vec!["catalog"]);
        assert_eq!(
            workspace.catalog(),
            catalog,
            "the order is stable across calls"
        );
    }

    #[test]
    fn column_drafts_are_data_not_state_changes() {
        let add = ColumnDraft::AddColumn {
            name: "score".into(),
            sql_type: "int".into(),
        };
        let retype = ColumnDraft::ChangeType {
            column: "name".into(),
            sql_type: "varchar(80)".into(),
        };
        let mut workspace = MemoryWorkspace::new();
        workspace.connect("local").unwrap();
        let before = workspace.table_columns("customers").unwrap();
        let drafts = vec![add, retype];
        let after = workspace.table_columns("customers").unwrap();
        assert_eq!(before, after, "drafts alone change no columns");
        assert_eq!(drafts.len(), 2);
    }

    #[test]
    fn drafts_preview_as_alter_statements() {
        let add = ColumnDraft::AddColumn {
            name: "score".into(),
            sql_type: "int".into(),
        };
        assert_eq!(
            add.sql("customers"),
            "ALTER TABLE customers ADD COLUMN score int;"
        );
        let retype = ColumnDraft::ChangeType {
            column: "name".into(),
            sql_type: "varchar(80)".into(),
        };
        assert_eq!(
            retype.sql("customers"),
            "ALTER TABLE customers ALTER COLUMN name TYPE varchar(80);",
            "a retype draft shows its ALTER COLUMN ... TYPE SQL"
        );
    }

    #[test]
    fn applying_a_draft_adds_the_column_and_the_port_records_it() {
        let mut workspace = MemoryWorkspace::new();
        workspace.connect("local").unwrap();
        let sql = "ALTER TABLE customers ADD COLUMN score int;";
        workspace.apply_ddl("customers", sql).unwrap();
        let columns = workspace.table_columns("customers").unwrap();
        assert_eq!(columns.len(), 9);
        assert_eq!(columns[8].name, "score");
        assert_eq!(columns[8].sql_type, "int");
        let page = workspace
            .open_table("customers", 0, 25, None, None)
            .unwrap();
        assert!(
            page.rows.iter().all(|row| row.len() == 9),
            "rows grow with the column"
        );
        assert_eq!(page.rows[0][8], "NULL");
        assert_eq!(
            workspace.applied_ddl(),
            vec![sql.to_owned()],
            "the port records what it applied"
        );

        workspace
            .apply_ddl(
                "customers",
                "ALTER TABLE customers ALTER COLUMN score TYPE bigint;",
            )
            .unwrap();
        assert_eq!(
            workspace.table_columns("customers").unwrap()[8].sql_type,
            "bigint"
        );
    }

    #[test]
    fn a_failed_apply_changes_nothing() {
        let mut workspace = MemoryWorkspace::new();
        workspace.connect("local").unwrap();
        assert!(workspace
            .apply_ddl("orders", "ALTER TABLE orders ADD COLUMN x int;")
            .is_err());
        assert_eq!(
            workspace.table_columns("orders").unwrap().len(),
            2,
            "read-only tables refuse"
        );
        assert!(workspace
            .apply_ddl("customers", "DROP TABLE nope;")
            .is_err());
        assert_eq!(
            workspace.table_columns("customers").unwrap().len(),
            8,
            "unknown statements refuse"
        );
        assert!(
            workspace
                .apply_ddl(
                    "customers",
                    "ALTER TABLE customers ADD COLUMN ok int;\nDROP TABLE nope;"
                )
                .is_err(),
            "one bad line fails the whole script"
        );
        assert_eq!(
            workspace.table_columns("customers").unwrap().len(),
            8,
            "nothing half-applied"
        );
        assert!(
            workspace.applied_ddl().is_empty(),
            "failures are not recorded"
        );
    }

    #[test]
    fn an_invalid_setting_is_rejected_and_the_old_values_stay() {
        let mut workspace = MemoryWorkspace::new();
        let before = workspace.read_settings();
        assert_eq!(before.len(), 3);
        assert!(before.contains(&Setting::TablePageSize { rows: 25 }));

        assert!(workspace
            .write_setting(Setting::TablePageSize { rows: 0 })
            .is_err());
        assert!(workspace
            .write_setting(Setting::TablePageSize { rows: 501 })
            .is_err());
        assert!(workspace
            .write_setting(Setting::QueryMaxRows { rows: 0 })
            .is_err());
        assert_eq!(
            workspace.read_settings(),
            before,
            "failed writes leave every entry at its old value"
        );

        assert!(workspace
            .write_setting(Setting::TablePageSize { rows: 50 })
            .is_ok());
        let after = workspace.read_settings();
        assert!(after.contains(&Setting::TablePageSize { rows: 50 }));
        assert!(
            after.contains(&Setting::Theme { dark: true }),
            "the other entries survive"
        );
        assert!(after.contains(&Setting::QueryMaxRows { rows: 100 }));
        assert_eq!(after.len(), 3, "one entry per kind, replaced in place");

        assert!(workspace
            .write_setting(Setting::Theme { dark: false })
            .is_ok());
        assert!(workspace
            .read_settings()
            .contains(&Setting::Theme { dark: false }));
    }

    #[test]
    fn context_directory_setting_accepts_empty_and_bounded_paths() {
        let mut workspace = MemoryWorkspace::new();
        workspace
            .write_setting(Setting::ContextDir {
                path: String::new(),
            })
            .unwrap();
        workspace
            .write_setting(Setting::ContextDir {
                path: "/tmp/datazen-context".into(),
            })
            .unwrap();
        let before = workspace.read_settings();
        assert!(before.contains(&Setting::ContextDir {
            path: "/tmp/datazen-context".into(),
        }));
        assert!(workspace
            .write_setting(Setting::ContextDir {
                path: "x".repeat(4097),
            })
            .is_err());
        assert_eq!(workspace.read_settings(), before);
    }

    #[test]
    fn layout_settings_validate_and_dedup_per_region_key() {
        let mut workspace = MemoryWorkspace::new();

        // A valid size lands; the same region key replaces in place, a
        // different region key coexists (L1).
        workspace
            .write_setting(Setting::Layout {
                key: "navigator-width".into(),
                value: 280,
            })
            .unwrap();
        workspace
            .write_setting(Setting::Layout {
                key: "editor-height".into(),
                value: 320,
            })
            .unwrap();
        workspace
            .write_setting(Setting::Layout {
                key: "navigator-width".into(),
                value: 300,
            })
            .unwrap();
        let settings = workspace.read_settings();
        assert!(settings.contains(&Setting::Layout {
            key: "navigator-width".into(),
            value: 300
        }));
        assert!(settings.contains(&Setting::Layout {
            key: "editor-height".into(),
            value: 320
        }));
        let navigator = settings
            .iter()
            .filter(|s| matches!(s, Setting::Layout { key, .. } if key == "navigator-width"))
            .count();
        assert_eq!(navigator, 1, "one entry per region key");

        // The shared rules: bad keys and out-of-range sizes are refused, and
        // nothing changes.
        let before = workspace.read_settings();
        for bad in [
            Setting::Layout {
                key: "Navigator".into(),
                value: 280,
            },
            Setting::Layout {
                key: "has space".into(),
                value: 280,
            },
            Setting::Layout {
                key: "".into(),
                value: 280,
            },
            Setting::Layout {
                key: "navigator-width".into(),
                value: 0,
            },
            Setting::Layout {
                key: "navigator-width".into(),
                value: 10_001,
            },
        ] {
            assert!(
                workspace.write_setting(bad).is_err(),
                "the bad entry is refused"
            );
        }
        assert_eq!(
            workspace.read_settings(),
            before,
            "failed writes change nothing"
        );

        // The shared validation speaks for the scalar settings too.
        assert!(Setting::TablePageSize { rows: 999 }.validate().is_err());
        assert!(Setting::QueryMaxRows { rows: 0 }.validate().is_err());
        assert!(Setting::Layout {
            key: "editor-height".into(),
            value: 456
        }
        .validate()
        .is_ok());
    }

    #[test]
    fn a_connection_without_an_address_cannot_be_saved() {
        let mut workspace = MemoryWorkspace::new();
        let before = workspace.connections().len();
        let draft = |name: &str, engine: &str, address: &str| ConnectionDraft {
            name: name.into(),
            engine: engine.into(),
            address: address.into(),
            ..ConnectionDraft::default()
        };
        assert!(workspace
            .save_connection(&draft("Remote", "postgres", ""))
            .is_err());
        assert!(workspace
            .save_connection(&draft("Remote", "postgres", "   "))
            .is_err());
        assert_eq!(workspace.connections().len(), before, "nothing was saved");

        // The credential fields ride along without changing the memory
        // port's semantics (E5: the draft is the shared shape).
        let mut postgres = draft("Remote Postgres", "postgres", "db.example.com:5432");
        postgres.username = "app".into();
        postgres.database = "analytics".into();
        workspace.save_connection(&postgres).unwrap();
        let saved = workspace.connections().last().unwrap();
        assert_eq!(saved.id, "remote-postgres");
        assert_eq!(saved.name, "Remote Postgres");
        assert_eq!(saved.engine, "postgres");
        assert_eq!(workspace.connections().len(), before + 1);

        // A duplicate name gets its own id; both are in the port, not the keychain.
        workspace
            .save_connection(&draft("Remote Postgres", "mysql", "db2.example.com:3306"))
            .unwrap();
        assert_eq!(
            workspace.connections().last().unwrap().id,
            "remote-postgres-2"
        );
    }

    #[test]
    fn snippets_add_update_delete_and_refuse_duplicates() {
        let mut workspace = MemoryWorkspace::new();
        assert!(workspace.snippets().is_empty());
        workspace
            .save_snippet("top", "SELECT * FROM customers LIMIT 10")
            .unwrap();
        assert_eq!(workspace.snippets().len(), 1);

        assert!(
            workspace.save_snippet("top", "SELECT 1").is_err(),
            "a duplicate name is refused"
        );
        assert_eq!(
            workspace.snippets()[0].sql,
            "SELECT * FROM customers LIMIT 10",
            "the refused save changed nothing"
        );

        workspace.update_snippet("top", "SELECT 1").unwrap();
        assert_eq!(
            workspace.snippets()[0].sql,
            "SELECT 1",
            "update changes the sql"
        );
        assert!(workspace.update_snippet("missing", "SELECT 1").is_err());
        assert!(
            workspace.save_snippet("  ", "SELECT 1").is_err(),
            "a name is required"
        );

        workspace.delete_snippet("top").unwrap();
        assert!(workspace.snippets().is_empty());
        assert!(workspace.delete_snippet("top").is_err());
    }

    #[test]
    fn an_export_needs_a_range_to_get_a_job() {
        let mut workspace = MemoryWorkspace::new();
        assert!(
            workspace.start_export("csv", "").is_err(),
            "no range, no job"
        );
        assert!(workspace.start_export("csv", "   ").is_err());
        assert!(
            workspace.start_export("exe", "customers").is_err(),
            "unknown format"
        );
        let job = workspace.start_export("csv", "customers").unwrap();
        assert_eq!(job, 1, "job ids count from one");
        let second = workspace.start_export("json", "orders").unwrap();
        assert_eq!(second, 2);
    }

    #[test]
    fn a_progress_snapshot_advances_and_failures_show_their_error_line() {
        let mut workspace = MemoryWorkspace::new();
        let job = workspace.start_export("csv", "customers").unwrap();
        let first = workspace.job_progress(job).unwrap();
        assert_eq!(first.status, "running");
        assert_eq!(first.percent, 0);
        assert_eq!(first.log.len(), 2);
        let second = workspace.job_progress(job).unwrap();
        assert_eq!(second.percent, 50);
        let third = workspace.job_progress(job).unwrap();
        assert_eq!(third.status, "completed");
        assert_eq!(third.percent, 100);
        assert!(third.log.last() == Some(&"done".to_owned()));
        let settled = workspace.job_progress(job).unwrap();
        assert_eq!(settled, third, "a finished job stays settled");

        let broken = workspace.start_export("broken", "customers").unwrap();
        workspace.job_progress(broken).unwrap();
        workspace.job_progress(broken).unwrap();
        let failed = workspace.job_progress(broken).unwrap();
        assert_eq!(failed.status, "failed");
        assert!(
            failed.log.last() == Some(&"the port cannot write broken files".to_owned()),
            "the failure's error line is in the snapshot"
        );

        let missing = workspace.start_export("csv", "no-such-table").unwrap();
        workspace.job_progress(missing).unwrap();
        workspace.job_progress(missing).unwrap();
        let failed = workspace.job_progress(missing).unwrap();
        assert_eq!(failed.status, "failed");
        assert!(failed.log.last() == Some(&"no such table no-such-table".to_owned()));
        assert!(
            workspace.job_progress(999).is_none(),
            "an unknown job has no snapshot"
        );
    }

    #[test]
    fn a_backup_stops_and_reports_stopped() {
        let mut workspace = MemoryWorkspace::new();
        assert!(workspace.start_backup().is_err(), "no session, no backup");
        workspace.connect("local").unwrap();
        let job = workspace.start_backup().unwrap();
        let first = workspace.job_progress(job).unwrap();
        assert_eq!(first.status, "running");
        assert_eq!(first.log[1], "backing up the database");

        workspace.job_progress(job).unwrap();
        workspace.stop_job(job).unwrap();
        let stopped = workspace.job_progress(job).unwrap();
        assert_eq!(stopped.status, "stopped", "a stopped job reports stopped");
        assert!(stopped.log.last() == Some(&"stopped by the user".to_owned()));
        let settled = workspace.job_progress(job).unwrap();
        assert_eq!(settled, stopped, "stopped stays settled");

        assert!(
            workspace.stop_job(job).is_err(),
            "stopping twice is refused"
        );
        assert!(workspace.stop_job(999).is_err());
    }

    #[test]
    fn sync_endpoints_refuse_the_same_connection_twice() {
        let mut workspace = MemoryWorkspace::new();
        assert!(
            workspace.sync_endpoints("local", "local").is_err(),
            "the same end twice"
        );
        assert!(workspace.sync_endpoints("local", "missing").is_err());
        assert!(workspace.sync_endpoints("missing", "local").is_err());
        workspace.sync_endpoints("local", "replica").unwrap();

        // The replica connection sees no analytics tables.
        workspace.connect("replica").unwrap();
        let session = workspace.session().unwrap();
        assert!(session.tables.contains(&"customers".to_owned()));
        assert!(
            !session.tables.contains(&"catalog".to_owned()),
            "the replica lacks analytics"
        );
    }

    #[test]
    fn a_sync_preview_is_a_read_only_page() {
        let mut workspace = MemoryWorkspace::new();
        let page = workspace.sync_preview("local", "customers").unwrap();
        assert_eq!(page.table, "sync preview: customers");
        assert_eq!(page.rows.len(), 40);
        assert_eq!(page.read_only.as_deref(), Some("sync preview"));
        assert!(
            workspace.sync_preview("replica", "catalog").is_err(),
            "the replica cannot preview analytics"
        );
        assert!(workspace.sync_preview("local", "missing").is_err());
    }

    #[test]
    fn a_sync_without_selected_tables_gets_no_job() {
        let mut workspace = MemoryWorkspace::new();
        assert!(
            workspace.run_sync("local", "replica", &[]).is_err(),
            "no selection, no job"
        );
        assert!(workspace
            .run_sync("local", "local", &["customers".to_owned()])
            .is_err());
        let tables = vec!["customers".to_owned(), "orders".to_owned()];
        let job = workspace.run_sync("local", "replica", &tables).unwrap();
        let first = workspace.job_progress(job).unwrap();
        assert_eq!(first.status, "running");
        assert_eq!(first.log[1], "syncing local into replica");
        workspace.job_progress(job).unwrap();
        let done = workspace.job_progress(job).unwrap();
        assert_eq!(
            done.status, "completed",
            "a sync job finishes like the others"
        );
    }

    #[test]
    fn the_same_object_name_is_marked_on_both_ends() {
        let workspace = MemoryWorkspace::new();
        let objects = workspace.compare_objects("local", "replica").unwrap();
        let find = |name: &str| objects.iter().find(|object| object.name == name).unwrap();
        assert!(
            find("customers").present_on_target,
            "the same name is marked present"
        );
        assert!(find("orders").present_on_target);
        assert!(
            !find("catalog").present_on_target,
            "the replica lacks analytics"
        );
        assert_eq!(objects.len(), 3);
        assert!(workspace.compare_objects("local", "missing").is_err());
        // A connection against itself: every name matches.
        let same = workspace.compare_objects("local", "local").unwrap();
        assert!(same.iter().all(|object| object.present_on_target));
    }

    #[test]
    fn a_compare_plan_lists_missing_objects_and_can_be_empty() {
        let workspace = MemoryWorkspace::new();
        let plan = workspace.compare_plan("local", "replica").unwrap();
        assert!(
            plan.contains("CREATE TABLE catalog"),
            "the plan names the object the target lacks: {plan}"
        );
        assert!(plan.contains("-- missing on replica"));
        assert_eq!(
            workspace.compare_plan("local", "local").unwrap(),
            "",
            "the same endpoint twice: no differences, an empty plan"
        );
        assert!(workspace.compare_plan("local", "missing").is_err());
    }

    #[test]
    fn a_failed_plan_apply_keeps_the_plan() {
        let mut workspace = MemoryWorkspace::new();
        assert!(
            workspace.run_compare_plan("").is_err(),
            "an empty plan has nothing to apply"
        );
        assert!(workspace.run_compare_plan("   ").is_err());

        let plan = workspace.compare_plan("local", "replica").unwrap();
        let job = workspace.run_compare_plan(&plan).unwrap();
        workspace.job_progress(job).unwrap();
        workspace.job_progress(job).unwrap();
        let failed = workspace.job_progress(job).unwrap();
        assert_eq!(failed.status, "failed");
        assert!(
            failed.log.last() == Some(&"the replica cannot create analytics tables".to_owned()),
            "the failure says why"
        );
        // The difference is still there: the plan survives the failure.
        assert_eq!(workspace.compare_plan("local", "replica").unwrap(), plan);

        // A plan the port can apply finishes.
        let job = workspace
            .run_compare_plan("CREATE TABLE other (...);")
            .unwrap();
        workspace.job_progress(job).unwrap();
        workspace.job_progress(job).unwrap();
        let done = workspace.job_progress(job).unwrap();
        assert_eq!(done.status, "completed");
    }

    #[test]
    fn a_transfer_without_pairs_gets_no_job() {
        let mut workspace = MemoryWorkspace::new();
        assert!(workspace.run_transfer(&[]).is_err(), "no pairs, no job");
        let pairs = vec![("id".to_owned(), "id".to_owned())];
        let job = workspace.run_transfer(&pairs).unwrap();
        let first = workspace.job_progress(job).unwrap();
        assert_eq!(first.status, "running");
        assert_eq!(first.log[1], "transferring 1 column pairs");
        workspace.job_progress(job).unwrap();
        assert_eq!(workspace.job_progress(job).unwrap().status, "completed");
    }

    #[test]
    fn a_dashboard_starts_with_no_widgets() {
        let workspace = MemoryWorkspace::new();
        assert!(
            workspace.dashboard_widgets().is_empty(),
            "the widget list starts empty"
        );
    }

    #[test]
    fn a_bar_widget_gets_its_integers_from_the_port() {
        let mut workspace = MemoryWorkspace::new();
        assert!(
            workspace.save_dashboard_widget("", "select 1").is_err(),
            "a title is required"
        );
        let id = workspace
            .save_dashboard_widget("Weekly", "select 1")
            .unwrap();
        assert_eq!(id, 1);
        let bars = workspace.widget_bars(id).unwrap();
        assert_eq!(bars.first().map(|(label, _)| label.as_str()), Some("mon"));
        assert_eq!(bars[0].1, 0, "the zero bar is in the data");
        assert_eq!(bars.last().unwrap().1, 12, "the maximum is in the data");
        assert!(workspace.widget_bars(999).is_err());
        let second = workspace
            .save_dashboard_widget("Monthly", "select 2")
            .unwrap();
        assert_eq!(second, 2);
        assert_eq!(workspace.dashboard_widgets().len(), 2);
    }

    #[test]
    fn workflows_read_sorted_by_name() {
        let workspace = MemoryWorkspace::new();
        let workflows = workspace.workflows();
        let names: Vec<&str> = workflows.iter().map(|flow| flow.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["audit", "nightly-backup", "weekly-report"],
            "reads sort by name"
        );
        assert_eq!(workflows[0].steps, vec!["compare structures", "apply plan"]);
    }

    #[test]
    fn saving_a_workflow_replaces_its_steps() {
        let mut workspace = MemoryWorkspace::new();
        assert!(
            workspace.save_workflow("", &[]).is_err(),
            "a name is required"
        );
        workspace
            .save_workflow(
                "audit",
                &["reordered".to_owned(), "compare structures".to_owned()],
            )
            .unwrap();
        let audit = workspace
            .workflows()
            .into_iter()
            .find(|flow| flow.name == "audit")
            .unwrap();
        assert_eq!(audit.steps, vec!["reordered", "compare structures"]);
        let count = workspace.workflows().len();
        workspace
            .save_workflow("fresh", &["one".to_owned()])
            .unwrap();
        assert_eq!(workspace.workflows().len(), count + 1, "a new name appends");
    }

    #[test]
    fn workflow_runs_separate_failing_and_successful_steps() {
        let mut workspace = MemoryWorkspace::new();
        let results = workspace.run_workflow("audit").unwrap();
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].step, "compare structures");
        assert!(results[0].ok);
        assert_eq!(results[0].summary, "ok: 12 rows");
        assert_eq!(results[1].step, "apply plan");
        assert!(!results[1].ok, "the applying step fails");
        assert_eq!(results[1].summary, "the replica refused the plan");
        assert!(workspace.run_workflow("missing").is_err());
        let backup = workspace.run_workflow("nightly-backup").unwrap();
        assert!(
            backup.iter().all(|step| step.ok),
            "nothing to apply, all steps pass"
        );
    }

    #[test]
    fn table_ddl_returns_the_create_statement_or_empty() {
        let mut workspace = MemoryWorkspace::new();
        workspace.connect("local").unwrap();
        let ddl = workspace.table_ddl("customers").unwrap();
        assert!(ddl.starts_with("CREATE TABLE customers ("));
        assert!(ddl.contains("  id text"));
        assert!(ddl.contains("  name text"));
        assert!(ddl.ends_with(");"));
        assert_eq!(
            workspace.table_ddl("catalog").unwrap(),
            "",
            "external schema tables have no DDL to show"
        );
        assert!(workspace.table_ddl("missing").is_err());
    }

    #[test]
    fn table_columns_lists_one_entry_per_column() {
        let mut workspace = MemoryWorkspace::new();
        workspace.connect("local").unwrap();
        let columns = workspace.table_columns("customers").unwrap();
        assert_eq!(columns.len(), 8, "one row per column");
        assert_eq!(columns[0].name, "id");
        assert_eq!(columns[0].sql_type, "text");
        assert!(!columns[0].nullable, "the first column is the key");
        assert_eq!(columns[1].name, "name");
        assert!(columns[1].nullable);
        assert!(workspace.table_columns("missing").is_err());
    }

    #[test]
    fn a_compound_index_keeps_its_column_order() {
        let mut workspace = MemoryWorkspace::new();
        workspace.connect("local").unwrap();
        let indexes = workspace.table_indexes("customers").unwrap();
        assert_eq!(indexes.len(), 2);
        assert_eq!(indexes[0].name, "customers_pkey");
        assert_eq!(indexes[0].columns, vec!["id"]);
        assert!(indexes[0].unique);
        assert_eq!(
            indexes[1].columns,
            vec!["name", "city"],
            "the compound index keeps its column order"
        );
        assert!(!indexes[1].unique);
        assert!(workspace.table_indexes("missing").is_err());
    }

    #[test]
    fn a_compound_foreign_key_is_not_split() {
        let mut workspace = MemoryWorkspace::new();
        workspace.connect("local").unwrap();
        let keys = workspace.table_foreign_keys("orders").unwrap();
        assert_eq!(keys.len(), 1);
        assert_eq!(keys[0].name, "orders_customer_fk");
        assert_eq!(
            keys[0].columns,
            vec!["id", "name"],
            "this side stays together"
        );
        assert_eq!(keys[0].target_table, "customers");
        assert_eq!(
            keys[0].target_columns,
            vec!["id", "name"],
            "the target side too"
        );
        assert!(workspace.table_foreign_keys("catalog").unwrap().is_empty());
        assert!(workspace.table_foreign_keys("missing").is_err());
    }

    #[test]
    fn a_read_only_table_rejects_staging_and_commit() {
        let mut workspace = MemoryWorkspace::new();
        workspace.connect("local").unwrap();
        let page = workspace.open_table("orders", 0, 25, None, None).unwrap();
        assert_eq!(page.read_only.as_deref(), Some("no primary key"));
        assert!(
            workspace.stage_cell(0, "name", "x".into()).is_err(),
            "staging on a read-only page is rejected"
        );
        assert!(
            workspace.commit_staged().is_err(),
            "committing while a read-only page is open is rejected"
        );

        workspace
            .open_table("customers", 0, 25, None, None)
            .unwrap();
        workspace.stage_cell(0, "name", "ok".into()).unwrap();
        assert_eq!(
            workspace.commit_staged().unwrap(),
            1,
            "a writable table is unaffected"
        );
    }

    #[test]
    fn staging_addresses_the_row_behind_the_open_page() {
        let mut workspace = MemoryWorkspace::new();
        workspace.connect("local").unwrap();
        workspace
            .open_table("customers", 1, 25, None, None)
            .unwrap();
        workspace.stage_cell(0, "name", "staged".into()).unwrap();
        let again = workspace
            .open_table("customers", 1, 25, None, None)
            .unwrap();
        assert_eq!(again.rows[0][1], "staged", "page 2 row 0 is stored row 25");
        let first = workspace
            .open_table("customers", 0, 25, None, None)
            .unwrap();
        assert_eq!(first.rows[0][1], "customer-0");
        assert_eq!(first.rows[24][1], "customer-24");
    }

    #[test]
    fn the_unwired_adapter_answers_every_method_with_the_fixed_error() {
        let mut adapter = UnimplementedAdapter;
        assert_eq!(
            adapter.list_connections().unwrap_err(),
            DESKTOP_NOT_IMPLEMENTED,
            "list_connections is not wired yet"
        );
        assert_eq!(
            adapter
                .read_table_page("customers", 0, 25, None, None)
                .unwrap_err(),
            DESKTOP_NOT_IMPLEMENTED,
            "read_table_page is not wired yet"
        );
        let edits = vec![(0u32, String::from("name"), String::from("alice"))];
        assert_eq!(
            adapter.commit_cells("customers", &edits).unwrap_err(),
            DESKTOP_NOT_IMPLEMENTED,
            "commit_cells is not wired yet"
        );
        // N13: the workflow and dashboard surface starts declined like every
        // other host method; the memory port stays the fallback.
        assert_eq!(
            adapter.dashboard_widgets().unwrap_err(),
            DESKTOP_NOT_IMPLEMENTED,
            "dashboard_widgets is not wired yet"
        );
        assert_eq!(
            adapter
                .save_dashboard_widget("Users", "SELECT 1")
                .unwrap_err(),
            DESKTOP_NOT_IMPLEMENTED,
            "save_dashboard_widget is not wired yet"
        );
        assert_eq!(
            adapter.widget_bars(1).unwrap_err(),
            DESKTOP_NOT_IMPLEMENTED,
            "widget_bars is not wired yet"
        );
        assert_eq!(
            adapter.workflows().unwrap_err(),
            DESKTOP_NOT_IMPLEMENTED,
            "workflows is not wired yet"
        );
        assert_eq!(
            adapter
                .save_workflow("nightly", &["SELECT 1".to_owned()])
                .unwrap_err(),
            DESKTOP_NOT_IMPLEMENTED,
            "save_workflow is not wired yet"
        );
        assert_eq!(
            adapter.run_workflow("nightly").unwrap_err(),
            DESKTOP_NOT_IMPLEMENTED,
            "run_workflow is not wired yet"
        );
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeMcpLaunchPermission {
    Disabled,
    Enabled,
    Unavailable,
    Invalid,
}
