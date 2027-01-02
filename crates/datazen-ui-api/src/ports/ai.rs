use super::*;

pub trait AiPort {
    desktop_fallback! {
        false;
        fn supports_native_ai_chat(&self) -> bool;
        fn supports_native_sql_generation(&self) -> bool;
        fn supports_native_query_diagnosis(&self) -> bool;
        fn supports_native_skill_inventory(&self) -> bool;
        fn supports_ai_context_session_directory(&self) -> bool;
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
        fn read_native_ai_profiles(&self) -> native_ai_profiles::NativeAiProfiles;
        fn edit_native_ai_profiles(
            &mut self,
            _edit: native_ai_profiles::NativeAiProfileEdit,
        ) -> native_ai_profiles::NativeAiProfiles;
    }

    desktop_fallback! {
        Err(DESKTOP_NOT_IMPLEMENTED.into());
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
        fn save_native_ai_memory_export(
            &mut self,
            _path: std::path::PathBuf,
            _contents: String,
        ) -> Result<(), String>;
        fn read_native_ai_tool_bridge_settings(
            &self,
        ) -> Result<native_ai_profiles::NativeAiToolBridgeSettings, String>;
        fn set_native_ai_workflow_tool(
            &mut self,
            _workflow_id: &str,
            _enabled: bool,
        ) -> Result<native_ai_profiles::NativeAiToolBridgeSettings, String>;
        fn set_native_ai_plugin_tool(
            &mut self,
            _plugin_id: &str,
            _enabled: bool,
        ) -> Result<native_ai_profiles::NativeAiToolBridgeSettings, String>;
        fn check_native_ai_workflow_history(&self, _connection_id: &str) -> Result<(), String>;
    }
}
