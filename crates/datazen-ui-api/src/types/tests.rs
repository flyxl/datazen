// The aggregate's own pins: the surface itself. The sibling modules'
// literal tables and wire pins live with their definitions; this module
// only pins that the ONE surface carries every name React's
// `types/index.ts` exports (plus the documented inline-name extras) —
// a compile-level identity, since a missing re-export fails to compile
// here before any runtime assertion runs.

/// Forces the type to be nameable through the aggregate path: the whole
/// test is the name resolution.
fn pin<T>() {}

#[test]
fn the_aggregate_surface_reexports_every_react_export() {
    // ── extensions/generated + extension-points ──
    pin::<crate::types::DatabaseType>();
    pin::<crate::types::SslMode>();
    pin::<crate::types::DatabaseObjectKind>();
    pin::<crate::types::CountStrategy>();

    // ── backend-client's query-stream half ──
    pin::<crate::types::Value>();
    pin::<crate::types::ColumnInfo>();
    pin::<crate::types::QueryResult>();
    pin::<crate::types::StatementResult>();
    pin::<crate::types::MultiQueryResult>();
    pin::<crate::types::QueryStreamEvent>();

    // ── backend-client's driver-command catalog ──
    pin::<crate::types::CommandCategory>();
    pin::<crate::types::CommandAccessLevel>();
    pin::<crate::types::DriverSaveDialogSpec>();
    pin::<crate::types::DriverCommandMetadata>();
    pin::<crate::types::DriverCommandDefinition>();

    // ── driver-sdk's tunnel vocabulary ──
    pin::<crate::types::TunnelKind>();
    pin::<crate::types::TunnelSource>();
    pin::<crate::types::SshAuthMethod>();
    pin::<crate::types::HttpProxyTunnelConfig>();
    pin::<crate::types::WebSocketTunnelConfig>();
    pin::<crate::types::SavedTunnel>();
    pin::<crate::types::SavedTunnelSshConfig>();
    pin::<crate::types::SavedTunnelSummary>();
    pin::<crate::types::TunnelUsage>();

    // ── `export * from './filters'` ──
    pin::<crate::types::FilterCondition>();
    pin::<crate::types::FilterOperator>();
    pin::<crate::types::FilterConnector>();
    let _ = crate::types::EXISTING_FILTER_OPERATORS;
    let _ = crate::types::SHARED_FILTER_OPERATORS;
    let _ = crate::types::DIALECT_FILTER_OPERATORS;

    // ── `./keyset` ──
    pin::<crate::types::CursorValue>();
    pin::<crate::types::KeysetUnavailableReason>();
    pin::<crate::types::OrderColumn>();
    pin::<crate::types::PagePagingInfo>();
    pin::<crate::types::PagingMode>();

    // ── the connection facade's own declarations ──
    pin::<crate::types::SshTunnelConfig>();
    pin::<crate::types::ConnectionConfig>();
    pin::<crate::types::ServerInfo>();
    pin::<crate::types::DriverCapabilities>();
    pin::<crate::types::DatabaseObject>();
    pin::<crate::types::PrivilegeGrant>();
    pin::<crate::types::ExplainPlanDetail>();
    pin::<crate::types::ExplainPlanNode>();
    pin::<crate::types::ExplainResult>();
    pin::<crate::types::QueryHistoryEntry>();
    pin::<crate::types::HistorySort>();
    pin::<crate::types::QueryHistoryPage>();
    pin::<crate::types::FavoriteQuery>();
    pin::<crate::types::ContextEntry>();
    pin::<crate::types::ContextKind>();
    pin::<crate::types::ContextItem>();

    // ── the aliased settings trio ──
    pin::<crate::types::McpPermissionMode>();
    pin::<crate::types::SqlFormatOptions>();
    pin::<crate::types::SqlExecutionStrategy>();

    // ── `./settings` ──
    pin::<crate::types::DefaultTableSort>();
    pin::<crate::types::GridDensity>();
    pin::<crate::types::RowCountMode>();

    // ── the app settings blob ──
    pin::<crate::types::AppSettings>();

    // ── the table-data and key-value shapes ──
    pin::<crate::types::SortCondition>();
    pin::<crate::types::KeyEntry>();
    pin::<crate::types::KeyScanResult>();
    pin::<crate::types::KeyDetail>();
    pin::<crate::types::TableDataResult>();

    // ── the driver-sdk catalog block ──
    pin::<crate::types::TableType>();
    pin::<crate::types::TableInfo>();
    pin::<crate::types::ColumnSchema>();
    pin::<crate::types::IndexInfo>();
    pin::<crate::types::ForeignKeyInfo>();
    pin::<crate::types::TableSchema>();
    pin::<crate::types::TableOptionsSnapshot>();

    // ── `export * from './ai'` (the whole ai.ts surface) ──
    pin::<crate::types::AiAgentMode>();
    pin::<crate::types::AiChatAttribution>();
    pin::<crate::types::AiChatContextSnapshot>();
    pin::<crate::types::AiChatInjectionEvent>();
    pin::<crate::types::AiChatInjectionSnapshot>();
    pin::<crate::types::AiChatMessage>();
    pin::<crate::types::AiChatResultPreview>();
    pin::<crate::types::AiChatSession>();
    pin::<crate::types::AiDataEgressLevel>();
    pin::<crate::types::AiLoadedSkill>();
    pin::<crate::types::AiMemoryCandidatesEvent>();
    pin::<crate::types::AiMemoryCloudPolicy>();
    pin::<crate::types::AiMemoryCorrectionInput>();
    pin::<crate::types::AiMemoryCreateInput>();
    pin::<crate::types::AiMemoryEntry>();
    pin::<crate::types::AiMemoryExtractionInput>();
    pin::<crate::types::AiMemoryKind>();
    pin::<crate::types::AiMemoryListParams>();
    pin::<crate::types::AiMemoryPage>();
    pin::<crate::types::AiMemoryReference>();
    pin::<crate::types::AiMemoryScopeKind>();
    pin::<crate::types::AiMemorySensitivity>();
    pin::<crate::types::AiMemorySettings>();
    pin::<crate::types::AiMemorySource>();
    pin::<crate::types::AiMemorySqlSample>();
    pin::<crate::types::AiMemoryStaleInput>();
    pin::<crate::types::AiMemoryStats>();
    pin::<crate::types::AiMemoryStatus>();
    pin::<crate::types::AiMemoryUpdateInput>();
    pin::<crate::types::AiMessageRole>();
    pin::<crate::types::AiMessageStatus>();
    pin::<crate::types::AiModelProfile>();
    pin::<crate::types::AiPreviewCell>();
    pin::<crate::types::AiProviderConfig>();
    pin::<crate::types::AiProviderType>();
    pin::<crate::types::AiQuestion>();
    pin::<crate::types::AiQuestionOption>();
    pin::<crate::types::AiSafetyGateConfig>();
    pin::<crate::types::AiSessionDetail>();
    pin::<crate::types::AiSessionMessage>();
    pin::<crate::types::AiSessionMessageInput>();
    pin::<crate::types::AiSessionSummary>();
    pin::<crate::types::AiSessionUpsertInput>();
    pin::<crate::types::AiSettingsConfig>();
    pin::<crate::types::AiSkillContent>();
    pin::<crate::types::AiSkillSource>();
    pin::<crate::types::AiSkillSummary>();
    pin::<crate::types::AiSkillsSettings>();
    pin::<crate::types::AiToolCall>();
    pin::<crate::types::AiToolPermissionPolicy>();
    pin::<crate::types::AiToolResult>();
    pin::<crate::types::AiWriteApplyReceipt>();
    pin::<crate::types::AiWriteAuditDecision>();
    pin::<crate::types::AiWriteAuditDecisionKind>();
    pin::<crate::types::AiWriteAuditRecord>();
    pin::<crate::types::AiWriteImpact>();
    pin::<crate::types::AiWriteProposal>();
    pin::<crate::types::AiWriteStatement>();
    pin::<crate::types::Bottleneck>();
    pin::<crate::types::BottleneckSeverity>();
    pin::<crate::types::DiagnosisResult>();
    pin::<crate::types::ExplainAnalysis>();
    pin::<crate::types::ExplainSuggestion>();
    pin::<crate::types::ModelInfo>();
    pin::<crate::types::PromptTemplate>();
    pin::<crate::types::ProviderListItem>();
    pin::<crate::types::StreamChunkPayload>();
    pin::<crate::types::StreamChunkUsage>();
    pin::<crate::types::StreamErrorPayload>();
    let _ = crate::types::DEFAULT_AI_MEMORY_SETTINGS;
    let _ = crate::types::DEFAULT_AI_SKILLS_SETTINGS;

    // ── the workflow block (twenty-four names) + the pre-lift aliases ──
    pin::<crate::types::ErrorHandlingConfig>();
    pin::<crate::types::MergeSource>();
    pin::<crate::types::StepExecutionResult>();
    pin::<crate::types::StepStatus>();
    pin::<crate::types::TransformColumn>();
    pin::<crate::types::WorkflowBlock>();
    pin::<crate::types::WorkflowBlockRetry>();
    pin::<crate::types::WorkflowBlockType>();
    pin::<crate::types::WorkflowDefinition>();
    pin::<crate::types::WorkflowExecuteRequest>();
    pin::<crate::types::WorkflowExecutionResult>();
    pin::<crate::types::WorkflowIdRequest>();
    pin::<crate::types::WorkflowListItem>();
    pin::<crate::types::WorkflowOutput>();
    pin::<crate::types::WorkflowRunGetRequest>();
    pin::<crate::types::WorkflowRunListItem>();
    pin::<crate::types::WorkflowRunRecord>();
    pin::<crate::types::WorkflowRunsListRequest>();
    pin::<crate::types::WorkflowSaveRequest>();
    pin::<crate::types::WorkflowSchedule>();
    pin::<crate::types::WorkflowStep>();
    pin::<crate::types::WorkflowStepType>();
    pin::<crate::types::WorkflowVariable>();
    pin::<crate::types::WorkflowYamlSaveRequest>();
    pin::<crate::types::HistoryListItem>();
    pin::<crate::types::HistoryEntry>();

    // ── the diagnosis/analysis block ──
    pin::<crate::types::ConnectionDiagnosis>();
    pin::<crate::types::ConnectionSolution>();
    pin::<crate::types::QueryCategory>();
    pin::<crate::types::QueryAnalysis>();

    // ── the data-sync block ──
    pin::<crate::types::TableCompareStatus>();
    pin::<crate::types::SyncObjectKind>();
    pin::<crate::types::TableComparison>();
    pin::<crate::types::ColumnDiffEntry>();
    pin::<crate::types::ChangedColumnDiff>();
    pin::<crate::types::CheckConstraintDiffEntry>();
    pin::<crate::types::TableOptionsDiff>();
    pin::<crate::types::TableSchemaDiff>();

    // ── the MCP client/status/approval/audit block ──
    pin::<crate::types::McpServerConfig>();
    pin::<crate::types::McpClientStatus>();
    pin::<crate::types::McpHttpStatus>();
    pin::<crate::types::McpToolInfo>();
    pin::<crate::types::McpApprovalRequest>();
    pin::<crate::types::McpApprovalDecision>();
    pin::<crate::types::McpAuditRecord>();
    // The aggregate's one value export.
    let _ = crate::types::is_valid_mcp_server_id;

    // ── the documented inline-name extras ride the same surface ──
    pin::<crate::types::FilterConnector>();
    pin::<crate::types::McpHttpTransport>();
    pin::<crate::types::McpAuditDecision>();
    pin::<crate::types::LogLevel>();
    pin::<crate::types::OnboardingState>();
    pin::<crate::types::ErrorHandlingStrategy>();
    pin::<crate::types::WorkflowVisibility>();
    pin::<crate::types::ResultCompleteness>();
    pin::<crate::types::TransactionState>();
    pin::<crate::types::SessionContextConfidence>();
    pin::<crate::types::WritableMapping>();
    pin::<crate::types::ResultProvenance>();
    pin::<crate::types::RuntimeResultBinding>();
    pin::<crate::types::SessionContext>();
    pin::<crate::types::SessionHandle>();
    pin::<crate::types::Counter>();
}

#[test]
fn the_two_query_history_definitions_are_one() {
    // The reconciliation's compile-level proof: the aggregate's
    // `QueryHistoryPage` IS `ai_memory_patterns`' lean mirror (and its
    // `HistorySort`), not a second definition — type identity, not
    // just field parity.
    fn same<T>(_: &T, _: &T) {}
    let page = crate::ai_memory_patterns::QueryHistoryPage::default();
    let via_aggregate: crate::types::QueryHistoryPage = page.clone();
    same(&page, &via_aggregate);
    let sort = crate::ai_memory_patterns::HistorySort::Recent;
    let via_aggregate_sort: crate::types::HistorySort = sort;
    assert_eq!(sort.as_str(), via_aggregate_sort.as_str());
    assert_eq!(via_aggregate.entries.len(), 0);
    assert_eq!(via_aggregate.total, 0);
}

#[test]
fn the_alias_reexports_are_type_identities() {
    // `SavedTunnelSshConfig` is `SshTunnelConfig` (T128's fold), and
    // the pre-lift history aliases are the workflow run types — one
    // definition each, alias re-exported.
    fn same<T>(_: &T, _: &T) {}
    let tunnel = crate::connection_types::SshTunnelConfig {
        enabled: false,
        host: "h".into(),
        port: 22,
        username: "u".into(),
        auth_method: crate::connection_types::SshAuthMethod::Password,
        password: None,
        private_key_path: None,
        passphrase: None,
        jump: None,
    };
    let as_ssh_leg: crate::types::SavedTunnelSshConfig = tunnel.clone();
    same(&tunnel, &as_ssh_leg);

    let item = crate::types::workflow::WorkflowRunListItem {
        id: "r".into(),
        workflow_id: "w".into(),
        workflow_name: "n".into(),
        success: true,
        total_time_ms: 1,
        created_at: "t".into(),
    };
    let as_history_list_item: crate::types::HistoryListItem = item.clone();
    same(&item, &as_history_list_item);
    assert_eq!(as_history_list_item.workflow_name, "n");

    let record = crate::types::workflow::WorkflowRunRecord {
        id: "r".into(),
        workflow_id: "w".into(),
        workflow_name: "n".into(),
        variables: Default::default(),
        result: std::sync::Arc::new(crate::ai_store_types::WorkflowExecutionResult {
            success: true,
            final_output: String::new(),
            steps: Vec::new(),
            total_time_ms: 1,
            error: None,
        }),
        created_at: "t".into(),
    };
    let as_history_entry: crate::types::HistoryEntry = record.clone();
    same(&record, &as_history_entry);
    assert_eq!(as_history_entry.result.success, true);
}
