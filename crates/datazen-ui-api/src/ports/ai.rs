use super::*;

pub trait AiPort {
    desktop_fallback! {
        false;
        /// Main-window decisions for approval producers owned by this host.
        fn supports_native_ai_chat(&self) -> bool;
        /// Whether this adapter can run the shared, session-bound NL-to-SQL use case.
        fn supports_native_sql_generation(&self) -> bool;
        /// Whether the adapter can diagnose a failed query on its original target.
        fn supports_native_query_diagnosis(&self) -> bool;
        fn supports_native_skill_inventory(&self) -> bool;
        fn supports_ai_context_session_directory(&self) -> bool;
        /// Called with the result of the current mount's explicit Folder chooser, never from text input.
        fn stage_ai_context_session_directory(
            &mut self,
            _owner: u64,
            _path: std::path::PathBuf,
        ) -> bool;
        fn supports_ai_context_durable_directory(&self) -> bool;
        fn save_ai_context_durable_directory(&mut self, _owner: u64) -> bool;
        fn revoke_ai_context_durable_directory(&mut self) -> bool;
        fn approve_ai_context_session_directory(&mut self, _owner: u64) -> bool;
        fn supports_ai_context_open(&self) -> bool;
        /// The real encrypted model profile store exposed from native Settings.
        fn supports_local_model_actions(&self) -> bool;
        fn supports_native_ai_profiles(&self) -> bool;
        fn supports_native_ai_memory_management(&self) -> bool;
        fn supports_native_ai_tool_bridge(&self) -> bool;
    }

    desktop_fallback! {
        None;
        fn begin_native_ai_chat(
            &mut self,
            _request: native_ai_chat::NativeAiChatRequest,
        ) -> Option<String>;
        /// List context-directory entries for the Native NL-to-SQL picker. Paths
        /// in these entries are relative and are revalidated by the host when read.
        fn list_native_ai_context_files(&self) -> Option<Vec<ContextEntry>>;
        fn begin_native_sql_generation(
            &mut self,
            _request: native_sql_generation::NativeSqlGenerationRequest,
        ) -> Option<String>;
        fn begin_native_query_diagnosis(
            &mut self,
            _request: native_query_diagnosis::NativeQueryDiagnosisRequest,
        ) -> Option<String>;
        fn native_approval_port(&mut self) -> Option<&mut dyn native_approvals::NativeApprovalPort>;
        /// Only the explicit Skills folder-picker result, not a context folder or saved path.
        fn begin_native_skill_inventory(
            &self,
            _settings: AiSkillsSettings,
        ) -> Option<std::sync::mpsc::Receiver<Result<Vec<AiSkillSummary>, ()>>>;
        fn begin_local_model_action(
            &mut self,
            _action: native_ai_profiles::LocalModelAction,
        ) -> Option<native_ai_profiles::LocalModelDelivery>;
    }

    fn cancel_native_ai_chat(&mut self, _request_id: &str) {}

    desktop_fallback! {
        Vec::new();
        fn poll_native_ai_chat(&mut self) -> Vec<native_ai_chat::NativeAiChatUpdate>;
        fn poll_native_sql_generation(
            &mut self,
        ) -> Vec<native_sql_generation::NativeSqlGenerationUpdate>;
        fn poll_native_query_diagnosis(
            &mut self,
        ) -> Vec<native_query_diagnosis::NativeQueryDiagnosisUpdate>;
    }

    fn cancel_native_sql_generation(&mut self, _request_id: &str) {}

    fn cancel_native_query_diagnosis(&mut self, _request_id: &str) {}

    fn begin_ai_context_open(&mut self, _owner: u64) -> native_ai_profiles::ContextOpenStatus {
        native_ai_profiles::ContextOpenStatus::Refused
    }

    fn poll_ai_context_open(&mut self, _owner: u64) -> native_ai_profiles::ContextOpenStatus {
        native_ai_profiles::ContextOpenStatus::Refused
    }

    fn retire_ai_context_open(&mut self, _owner: u64) {}

    desktop_fallback! {
        Err(native_ai_profiles::NativeAiProfileError::Unsupported);
        /// Profile metadata for Settings. The port never returns saved API keys.
        fn read_native_ai_profiles(&self) -> native_ai_profiles::NativeAiProfiles;
        fn edit_native_ai_profiles(
            &mut self,
            _edit: native_ai_profiles::NativeAiProfileEdit,
        ) -> native_ai_profiles::NativeAiProfiles;
    }

    desktop_fallback! {
        Err(DESKTOP_NOT_IMPLEMENTED.into());
        /// Create one explicitly remembered private memory from the Native chat
        /// panel. Organization-scoped memories stay server-owned.
        fn create_native_ai_memory(
            &mut self,
            _input: AiMemoryCreateInput,
        ) -> Result<AiMemoryEntry, String>;
        fn read_native_ai_memories(
            &self,
            _params: &AiMemoryListParams,
        ) -> Result<AiMemoryPage, String>;
        fn read_native_ai_org_memories(
            &self,
            _limit: u64,
            _offset: u64,
        ) -> Result<AiMemoryPage, String>;
        fn read_native_ai_memory_stats(&self) -> Result<AiMemoryStats, String>;
        fn update_native_ai_memory(
            &mut self,
            _id: &str,
            _patch: AiMemoryUpdateInput,
        ) -> Result<AiMemoryEntry, String>;
        fn confirm_native_ai_memory(&mut self, _id: &str) -> Result<AiMemoryEntry, String>;
        fn reject_native_ai_memory(&mut self, _id: &str) -> Result<AiMemoryEntry, String>;
        fn delete_native_ai_memory(&mut self, _id: &str) -> Result<bool, String>;
        fn export_native_ai_memories(
            &self,
            _format: &str,
            _status: Option<AiMemoryStatus>,
        ) -> Result<String, String>;
        /// Write an export to a destination selected by the user through the
        /// host's save dialog. The host validates the path and commits atomically.
        fn save_native_ai_memory_export(
            &mut self,
            _path: std::path::PathBuf,
            _contents: String,
        ) -> Result<(), String>;
        /// Installed app declarations and ids enabled in Settings → AI. The Agent
        /// host re-resolves both plugin and workflow selections on every turn.
        fn read_native_ai_tool_bridge_settings(
            &self,
        ) -> Result<native_ai_profiles::NativeAiToolBridgeSettings, String>;
        /// Toggle one currently visible workflow in the Agent tool allowlist.
        fn set_native_ai_workflow_tool(
            &mut self,
            _workflow_id: &str,
            _enabled: bool,
        ) -> Result<native_ai_profiles::NativeAiToolBridgeSettings, String>;
        /// Toggle one installed app in the Agent tool allowlist.
        fn set_native_ai_plugin_tool(
            &mut self,
            _plugin_id: &str,
            _enabled: bool,
        ) -> Result<native_ai_profiles::NativeAiToolBridgeSettings, String>;
        /// Recheck both live connection and configured AI profiles on compact
        /// history reads and immediately before a confirmed clear.
        fn check_native_ai_workflow_history(&self, _connection_id: &str) -> Result<(), String>;
    }
}
