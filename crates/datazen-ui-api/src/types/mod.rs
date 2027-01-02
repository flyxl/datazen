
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
pub mod theme;
mod value_presentation;
pub mod wapp;
mod workflow;


pub use crate::connection_types::{
    ColumnSchema, ConnectionConfig, ContextEntry, DatabaseObject, DatabaseObjectKind, DatabaseType,
    DriverCapabilities, ExplainPlanDetail, ExplainPlanNode, ExplainResult, ForeignKeyInfo,
    HttpProxyTunnelConfig, IndexInfo, PrivilegeGrant, QueryHistoryEntry, SavedTunnel, ServerInfo,
    SshAuthMethod, SshTunnelConfig, SslMode, TableInfo, TableSchema, TableType, TunnelKind, Value,
    WebSocketTunnelConfig,
};


pub use crate::context_items::{ContextItem, ContextKind};

pub use crate::filter_types::{
    FilterCondition, FilterConnector, FilterOperator, DIALECT_FILTER_OPERATORS,
    EXISTING_FILTER_OPERATORS, SHARED_FILTER_OPERATORS,
};

pub use crate::keyset_types::{
    CursorValue, KeysetUnavailableReason, OrderColumn, PagePagingInfo, PagingMode,
};


pub use crate::ai_memory_patterns::{HistorySort, QueryHistoryPage};


pub use crate::ai_store_types::{
    ConnectionDiagnosis, ConnectionSolution, McpClientStatus, McpServerConfig, McpToolInfo,
    QueryAnalysis, QueryCategory, StepExecutionResult, StepStatus, WorkflowExecutionResult,
    WorkflowListItem, WorkflowVariable,
};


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


pub use crate::types::extension_points::CountStrategy;


pub use crate::types::query::{
    ColumnInfo, MultiQueryResult, QueryResult, QueryStreamEvent, ResultCompleteness,
    StatementResult,
};


pub use crate::types::driver_commands::{
    CommandAccessLevel, CommandCategory, DriverCommandDefinition, DriverCommandMetadata,
    DriverSaveDialogSpec,
};

pub use crate::types::client_settings::{
    SettingsMcpPermissionMode as McpPermissionMode,
    SettingsSqlExecutionStrategy as SqlExecutionStrategy,
    SettingsSqlFormatOptions as SqlFormatOptions, SettingsThemePreference, ThemePreferenceMode,
    WorkflowStepResultOrder,
};


pub use crate::types::table_settings::{
    DefaultTableSort, GridDensity, RowCountMode, TableDataPreferences, DEFAULT_GRID_ALTERNATING_ROWS,
    DEFAULT_GRID_AUTO_HIDE_SCROLLBAR, DEFAULT_GRID_DENSITY, DEFAULT_GRID_ROW_NUMBERS,
    DEFAULT_ROW_COUNT_ESTIMATE_THRESHOLD, DEFAULT_ROW_COUNT_MODE, DEFAULT_TABLE_SORT,
};


pub use crate::types::driver_sdk::{
    SavedTunnelSummary, TableOptionsSnapshot, TunnelSource, TunnelUsage,
};

pub use crate::connection_types::SshTunnelConfig as SavedTunnelSshConfig;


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


pub use crate::types::workflow::{
    ErrorHandlingConfig, ErrorHandlingStrategy, MergeSource, TransformColumn, WorkflowBlock,
    WorkflowBlockRetry, WorkflowBlockType, WorkflowDefinition, WorkflowExecuteRequest,
    WorkflowIdRequest, WorkflowOutput, WorkflowRunGetRequest, WorkflowRunListItem,
    WorkflowRunRecord, WorkflowRunsListRequest, WorkflowSaveRequest, WorkflowSchedule,
    WorkflowStep, WorkflowStepType, WorkflowVisibility, WorkflowYamlSaveRequest,
};

pub use crate::types::workflow::WorkflowRunListItem as HistoryListItem;
pub use crate::types::workflow::WorkflowRunRecord as HistoryEntry;


pub use crate::types::query::{
    Counter, ExecutionTarget, Id, NamespaceTarget, ObjectTarget, ResultProvenance,
    RuntimeResultBinding, SessionContext, SessionContextConfidence, SessionHandle, Timestamp,
    TransactionState, WritableMapping,
};

#[cfg(test)]
mod tests;
