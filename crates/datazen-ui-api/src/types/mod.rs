//! The types-family aggregate root — ported from React
//! `packages/frontend/src/types/index.ts` (tasklist T211, 588 lines).
//!
//! ## The aggregate story
//!
//! In React every consumer does `import type { X } from '../types'` — this
//! one file is the app's whole contract vocabulary. The file is an
//! **aggregate**: four-fifths of it re-exports vocabulary the sibling
//! modules already own (or that lives in `@datazen/backend-client` /
//! `@datazen/driver-sdk` / `@datazen/extension-points`), and the rest is
//! its own interface declarations. The port mirrors that shape: this
//! module is a **family root** that re-exports the already-ported sibling
//! modules as ONE vocabulary surface, and the submodules beside it carry
//! the members that were still missing — nothing is redefined, so the
//! vocabulary cannot fork.
//!
//! ## Naming decision: `types/mod.rs`, not `types_index.rs`
//!
//! The family's naming convention (`types/X.ts` → `X_types.rs`) would spell
//! this `index_types.rs`; the task's alternative was a flat
//! `types_index.rs`. Neither fits: the file's own declarations pull their
//! dependency vocabulary from **seven** upstream sources
//! (extension-points, backend-client's driverCommands/settings/workflow
//! files, driver-sdk, frontend `types/settings.ts` and
//! `lib/valuePresentation/settings.ts`), and the port of all of them under
//! the family's doc-and-test law would blow the repo's single-file limit
//! (AGENTS.md's 800-line rule). The Rust answer is the directory this
//! module heads — `src/types/` — one submodule per upstream source, this
//! `mod.rs` as the index. It also mirrors the React side's own shape:
//! `types/index.ts` indexes a directory, and so does this.
//!
//! ## Ownership map (who owns what; this root only re-exports)
//!
//! | Vocabulary | Rust owner |
//! |---|---|
//! | `DatabaseType`, `SslMode`, `DatabaseObjectKind`, `Value`, `TunnelKind`, `SshAuthMethod`, `HttpProxyTunnelConfig`, `WebSocketTunnelConfig`, `SavedTunnel`, `TableType`, `TableInfo`, `ColumnSchema`, `IndexInfo`, `ForeignKeyInfo`, `TableSchema`, `SshTunnelConfig`, `ConnectionConfig`, `ServerInfo`, `DriverCapabilities`, `DatabaseObject`, `PrivilegeGrant`, `ExplainPlanDetail/Node/Result`, `QueryHistoryEntry`, `ContextEntry` | `crate::connection_types` (T128, the `types/connection.ts` facade port — React's own NOTE records the two files' copies must not drift) |
//! | `ContextKind`, `ContextItem` | `crate::context_items` |
//! | `FilterOperator`, `EXISTING/SHARED/DIALECT_FILTER_OPERATORS`, `FilterCondition`, `FilterConnector` | `crate::filter_types` (T188) |
//! | `CursorValue`, `KeysetUnavailableReason`, `OrderColumn`, `PagePagingInfo`, `PagingMode` | `crate::keyset_types` (T234) |
//! | `HistorySort`, `QueryHistoryPage` | `crate::ai_memory_patterns` (T205's lean mirrors — see the reconciliation below) |
//! | `ConnectionDiagnosis`, `ConnectionSolution`, `QueryCategory`, `QueryAnalysis`, `McpServerConfig`, `McpClientStatus`, `McpToolInfo`, `StepStatus`, `StepExecutionResult`, `WorkflowExecutionResult`, `WorkflowListItem`, `WorkflowVariable` | `crate::ai_store_types` (T126's field-complete lean mirrors, whose docs name this port as their owner) |
//! | the `export * from './ai'` surface (~90 names) | `crate::ai_types` (T042) |
//! | `MonitorSettings` (the `AppSettings` field leg) | `crate::dashboard_types` (T159) — imported by React's index exactly the way this port imports it; **not** re-exported, because React's index does not re-export it either |
//! | `CountStrategy` | `types::extension_points` (new) |
//! | `TunnelSource`, `SavedTunnelSummary`, `TunnelUsage`, `TableOptionsSnapshot` | `types::driver_sdk` (new) |
//! | `ColumnInfo`, `QueryResult`, `StatementResult`, `MultiQueryResult`, `QueryStreamEvent` | `types::query` (new — the family T128's inventory deferred to "the aggregate that needs the names") |
//! | `CommandCategory`, `CommandAccessLevel`, `DriverSaveDialogSpec`, `DriverCommandMetadata`, `DriverCommandDefinition` | `types::driver_commands` (new) |
//! | `McpPermissionMode` (= backend-client's `SettingsMcpPermissionMode`), `SqlFormatOptions` (= `SettingsSqlFormatOptions`), `SqlExecutionStrategy` (= `SettingsSqlExecutionStrategy`) | `types::client_settings` (new — defined once under the backend-client names, re-exported here under the frontend's alias, exactly React's aliasing) |
//! | the nineteen still-missing workflow names + the two pre-lift aliases (`HistoryListItem`, `HistoryEntry`) | `types::workflow` (new) |
//! | `DefaultTableSort`, `GridDensity`, `RowCountMode` | `types::table_settings` (new) |
//! | `AppSettings` | `types::app_settings` (new — flattens `types::client_settings`' `UserPreferences`/`ExecutionSettings` legs the way TS interface extension does) |
//! | `SortCondition`, `TableDataResult`, `KeyEntry`, `KeyScanResult`, `KeyDetail` | `types::table_data` (new) |
//! | `TableCompareStatus`, `SyncObjectKind`, `TableComparison`, `ColumnDiffEntry`, `ChangedColumnDiff`, `CheckConstraintDiffEntry`, `TableOptionsDiff`, `TableSchemaDiff` | `types::sync_diff` (new) |
//! | `FavoriteQuery` | `types::favorites` (new) |
//! | `McpHttpStatus`, `McpApprovalRequest`, `McpApprovalDecision`, `McpAuditRecord`, `isValidMcpServerId` | `types::mcp` (new — `McpServerConfig`/`McpClientStatus`/`McpToolInfo` are the `ai_store_types` mirrors above, `platform_shared`'s `WebMcp*` is the web host's different vocabulary) |
//!
//! ## The `QueryHistoryPage` reconciliation
//!
//! React's index.ts declares `QueryHistoryPage { entries, total }` — and
//! T205's `ai_memory_patterns` lean mirror is **exactly that shape**
//! (`entries: Vec<QueryHistoryEntry>`, `total: u64`, with `HistorySort` as
//! its sibling): the index copy is *not* richer, so there is nothing to
//! fold. **One definition wins: the `ai_memory_patterns` one** (it is
//! field-complete, already at the crate root, and its docs say React reads
//! `entries` only while the field rides as the command's own contract);
//! this root re-exports it and adds no second definition. Should the
//! commands/query port later want a wire mirror, it re-exports the same
//! name.
//!
//! ## Surface law
//!
//! The root's `pub use` surface covers the React file's export list
//! exactly: every name importable from `'../types'` is importable from
//! `crate::types` (the test suite pins this as a compile-level identity —
//! see `the_aggregate_surface_reexports_every_react_export`). The only
//! extras are the family-law names React declares *inline* inside exported
//! shapes (`FilterConnector`, `McpHttpTransport`, `McpAuditDecision`,
//! `LogLevel`, `OnboardingState`, the session-context legs) and the
//! `SavedTunnelSshConfig` alias — Rust needs them nameable where React's
//! surface structurally requires them; types that React imports without
//! re-exporting (`UserPreferences`, `ExecutionSettings`,
//! `StoredValuePresentationSettings`, `MonitorSettings`,
//! `QueryResultArtifacts`) deliberately stay off the surface, reachable
//! via their submodule paths, mirroring React's own import-only
//! reachability.
//!
//! One-surface ergonomics: consumers import from `crate::types` (or the
//! crate root, which re-exports the aggregate's new vocabulary), never
//! from the individual family modules — the same single-import-path habit
//! the React app has.

mod app_settings;
mod client_settings;
mod driver_commands;
mod driver_sdk;
mod extension_points;
mod favorites;
mod mcp;
mod query;
mod sync_diff;
mod table_data;
mod table_settings;
// T276: the theme preference facade — off the aggregate's re-export surface
// (React's types/theme.ts has its own importers; the module path is the
// twin of React's own import path).
pub mod theme;
mod value_presentation;
// T295: the wapp host contract mirror — off the aggregate's re-export
// surface the same way (the wapps views import `'../types/wapp'`
// directly).
pub mod wapp;
mod workflow;

// ── Re-export group: `types/connection.ts`'s facade vocabulary (T128) ───────
// The aggregate's biggest block: everything index.ts re-exports (or
// re-declares as its own copy — the two files' NOTE-recorded twins) from
// the connection facade.

pub use crate::connection_types::{
    ColumnSchema, ConnectionConfig, ContextEntry, DatabaseObject, DatabaseObjectKind, DatabaseType,
    DriverCapabilities, ExplainPlanDetail, ExplainPlanNode, ExplainResult, ForeignKeyInfo,
    HttpProxyTunnelConfig, IndexInfo, PrivilegeGrant, QueryHistoryEntry, SavedTunnel, ServerInfo,
    SshAuthMethod, SshTunnelConfig, SslMode, TableInfo, TableSchema, TableType, TunnelKind, Value,
    WebSocketTunnelConfig,
};

// ── Re-export group: the context, filter and keyset families ───────────────

pub use crate::context_items::{ContextItem, ContextKind};

// React's `export * from './filters'` — everything `types/filters.ts`
// declares, plus `FilterConnector` (the Rust-given name of the inline
// `'and' | 'or'` union inside `FilterCondition`; T188 exported it at the
// crate root the same way).
pub use crate::filter_types::{
    FilterCondition, FilterConnector, FilterOperator, DIALECT_FILTER_OPERATORS,
    EXISTING_FILTER_OPERATORS, SHARED_FILTER_OPERATORS,
};

// React's keyset re-export block — the five names `types/index.ts` lists.
pub use crate::keyset_types::{
    CursorValue, KeysetUnavailableReason, OrderColumn, PagePagingInfo, PagingMode,
};

// ── Re-export group: query history (the T205 reconciliation above) ─────────

pub use crate::ai_memory_patterns::{HistorySort, QueryHistoryPage};

// ── Re-export group: the ai store's lean mirrors (T126) ─────────────────────
// The `types/index.ts` shapes the AI store port needed field-complete
// ahead of this port; their docs name this module as the owner, and this
// root re-exports them without redefining (single definitions, no fork).

pub use crate::ai_store_types::{
    ConnectionDiagnosis, ConnectionSolution, McpClientStatus, McpServerConfig, McpToolInfo,
    QueryAnalysis, QueryCategory, StepExecutionResult, StepStatus, WorkflowExecutionResult,
    WorkflowListItem, WorkflowVariable,
};

// ── Re-export group: `export * from './ai'` (T042) ──────────────────────────
// The full `types/ai.ts` export surface rides the aggregate, exactly the
// way React's star re-export carries it.

pub use crate::ai_types::{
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

// ── Re-export group: extension-points (`CountStrategy`) ─────────────────────

pub use crate::types::extension_points::CountStrategy;

// ── Re-export group: backend-client's query-stream half ─────────────────────

pub use crate::types::query::{
    ColumnInfo, MultiQueryResult, QueryResult, QueryStreamEvent, ResultCompleteness,
    StatementResult,
};

// ── Re-export group: backend-client's driver-command catalog ───────────────

pub use crate::types::driver_commands::{
    CommandAccessLevel, CommandCategory, DriverCommandDefinition, DriverCommandMetadata,
    DriverSaveDialogSpec,
};

// ── Re-export group: backend-client's settings trio, under React's alias ───
// index.ts re-exports `SettingsMcpPermissionMode as McpPermissionMode`
// (and the two siblings): one definition each in `types::client_settings`,
// alias re-exported here. The theme picker and settings share the same
// persisted preference and the mode used to resolve system appearance.
pub use crate::types::client_settings::{
    SettingsMcpPermissionMode as McpPermissionMode,
    SettingsSqlExecutionStrategy as SqlExecutionStrategy,
    SettingsSqlFormatOptions as SqlFormatOptions, SettingsThemePreference, ThemePreferenceMode,
    WorkflowStepResultOrder,
};

// ── Re-export group: frontend `types/settings.ts` (the table-read trio) ─────

pub use crate::types::table_settings::{
    DefaultTableSort, GridDensity, RowCountMode, TableDataPreferences, DEFAULT_GRID_ALTERNATING_ROWS,
    DEFAULT_GRID_AUTO_HIDE_SCROLLBAR, DEFAULT_GRID_DENSITY, DEFAULT_GRID_ROW_NUMBERS,
    DEFAULT_ROW_COUNT_ESTIMATE_THRESHOLD, DEFAULT_ROW_COUNT_MODE, DEFAULT_TABLE_SORT,
};

// ── Re-export group: driver-sdk's tunnel and table-options members ──────────

pub use crate::types::driver_sdk::{
    SavedTunnelSummary, TableOptionsSnapshot, TunnelSource, TunnelUsage,
};

// `SavedTunnelSshConfig` — driver-sdk's own declaration, field-identical to
// `SshTunnelConfig` (T128's documented fold: the TS split existed for a
// package boundary this crate does not have). One definition, alias
// re-exported — the aggregate's ninth tunnel name.
pub use crate::connection_types::SshTunnelConfig as SavedTunnelSshConfig;

// ── The aggregate's own declarations, per submodule ─────────────────────────

pub use crate::types::app_settings::{AppSettings, LogLevel, OnboardingState};
pub use crate::types::favorites::FavoriteQuery;
pub use crate::types::mcp::{
    is_valid_mcp_server_id, McpApprovalDecision, McpApprovalRequest, McpAuditDecision,
    McpAuditRecord, McpHttpStatus, McpHttpTransport,
};
pub use crate::types::sync_diff::{
    ChangedColumnDiff, CheckConstraintDiffEntry, ColumnDiffEntry, SyncObjectKind,
    TableCompareStatus, TableComparison, TableOptionsDiff, TableSchemaDiff,
};
pub use crate::types::table_data::{
    KeyDetail, KeyEntry, KeyScanResult, SortCondition, TableDataResult,
};

// ── Re-export group: backend-client's workflow vocabulary (W8 刀3c) ─────────
// The nineteen names the aggregate still owed (T126 owns the other five of
// React's twenty-four — re-exported in the ai-store block above), plus the
// two pre-lift compatibility aliases React's index.ts declares:
// `HistoryListItem` (= `WorkflowRunListItem`) and `HistoryEntry`
// (= `WorkflowRunRecord`) — the 运行历史词汇's historical naming.

pub use crate::types::workflow::{
    ErrorHandlingConfig, ErrorHandlingStrategy, MergeSource, TransformColumn, WorkflowBlock,
    WorkflowBlockRetry, WorkflowBlockType, WorkflowDefinition, WorkflowExecuteRequest,
    WorkflowIdRequest, WorkflowOutput, WorkflowRunGetRequest, WorkflowRunListItem,
    WorkflowRunRecord, WorkflowRunsListRequest, WorkflowSaveRequest, WorkflowSchedule,
    WorkflowStep, WorkflowStepType, WorkflowVisibility, WorkflowYamlSaveRequest,
};

pub use crate::types::workflow::WorkflowRunListItem as HistoryListItem;
pub use crate::types::workflow::WorkflowRunRecord as HistoryEntry;

// ── Re-export group: the session legs of the query-stream half ──────────────
// Rust-given names for unions/shapes React declares inline inside the
// re-exported `StatementResult`/`QueryStreamEvent` legs — exported so the
// surface's own types are nameable, the `FilterConnector` precedent.

pub use crate::types::query::{
    Counter, ExecutionTarget, Id, NamespaceTarget, ObjectTarget, ResultProvenance,
    RuntimeResultBinding, SessionContext, SessionContextConfidence, SessionHandle, Timestamp,
    TransactionState, WritableMapping,
};

#[cfg(test)]
mod tests;
