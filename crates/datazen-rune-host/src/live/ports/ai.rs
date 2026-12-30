use super::*;

impl datazen_ui_api::ports::AiPort for LiveAdapter {
    fn supports_native_ai_chat(&self) -> bool {
        true
    }

    fn begin_native_ai_chat(
        &mut self,
        request: datazen_ui_api::native_ai_chat::NativeAiChatRequest,
    ) -> Option<String> {
        if self.native_ai_chat.is_none() {
            self.native_ai_chat = native_ai_chat::NativeAiChat::new(
                self.data_dir.clone(),
                self.ai_profiles.clone(),
                self.approvals.clone(),
                Arc::clone(&self.native_mcp_clients),
                self.service.clone(),
                self.session.clone(),
                self.runtime.clone(),
                self.profiles.clone(),
                self.backend.clone(),
                self.workflows.clone(),
                self.workflow_history.clone(),
            )
            .ok();
        }
        self.native_ai_chat.as_mut()?.begin(request)
    }

    fn cancel_native_ai_chat(&mut self, request_id: &str) {
        if let Some(chat) = &mut self.native_ai_chat {
            chat.cancel(request_id);
        }
    }

    fn poll_native_ai_chat(&mut self) -> Vec<datazen_ui_api::native_ai_chat::NativeAiChatUpdate> {
        self.native_ai_chat
            .as_mut()
            .map_or_else(Vec::new, native_ai_chat::NativeAiChat::poll)
    }

    fn supports_native_sql_generation(&self) -> bool {
        true
    }

    fn list_native_ai_context_files(&self) -> Option<Vec<datazen_ui_api::ContextEntry>> {
        let settings = self.settings_document.lock().ok()?.clone();
        Some(crate::native_ai_context_files::list(
            &self.data_dir,
            &settings,
        ))
    }

    fn begin_native_sql_generation(
        &mut self,
        request: datazen_ui_api::native_sql_generation::NativeSqlGenerationRequest,
    ) -> Option<String> {
        if self.native_ai_chat.is_none() {
            self.native_ai_chat = native_ai_chat::NativeAiChat::new(
                self.data_dir.clone(),
                self.ai_profiles.clone(),
                self.approvals.clone(),
                Arc::clone(&self.native_mcp_clients),
                self.service.clone(),
                self.session.clone(),
                self.runtime.clone(),
                self.profiles.clone(),
                self.backend.clone(),
                self.workflows.clone(),
                self.workflow_history.clone(),
            )
            .ok();
        }
        self.native_ai_chat.as_mut()?.begin_sql_generation(request)
    }

    fn cancel_native_sql_generation(&mut self, request_id: &str) {
        if let Some(host) = &mut self.native_ai_chat {
            host.cancel_sql_generation(request_id);
        }
    }

    fn poll_native_sql_generation(
        &mut self,
    ) -> Vec<datazen_ui_api::native_sql_generation::NativeSqlGenerationUpdate> {
        self.native_ai_chat
            .as_mut()
            .map_or_else(Vec::new, native_ai_chat::NativeAiChat::poll_sql_generation)
    }

    fn supports_native_query_diagnosis(&self) -> bool {
        true
    }

    fn begin_native_query_diagnosis(
        &mut self,
        request: datazen_ui_api::native_query_diagnosis::NativeQueryDiagnosisRequest,
    ) -> Option<String> {
        if self.native_ai_chat.is_none() {
            self.native_ai_chat = native_ai_chat::NativeAiChat::new(
                self.data_dir.clone(),
                self.ai_profiles.clone(),
                self.approvals.clone(),
                Arc::clone(&self.native_mcp_clients),
                self.service.clone(),
                self.session.clone(),
                self.runtime.clone(),
                self.profiles.clone(),
                self.backend.clone(),
                self.workflows.clone(),
                self.workflow_history.clone(),
            )
            .ok();
        }
        self.native_ai_chat.as_mut()?.begin_query_diagnosis(request)
    }

    fn cancel_native_query_diagnosis(&mut self, request_id: &str) {
        if let Some(host) = &mut self.native_ai_chat {
            host.cancel_query_diagnosis(request_id);
        }
    }

    fn poll_native_query_diagnosis(
        &mut self,
    ) -> Vec<datazen_ui_api::native_query_diagnosis::NativeQueryDiagnosisUpdate> {
        self.native_ai_chat
            .as_mut()
            .map_or_else(Vec::new, native_ai_chat::NativeAiChat::poll_query_diagnosis)
    }

    fn native_approval_port(
        &mut self,
    ) -> Option<&mut dyn datazen_ui_api::native_approvals::NativeApprovalPort> {
        if let Some(chat) = &self.native_ai_chat {
            chat.retire_unavailable();
        }
        Some(&mut self.approvals)
    }

    #[cfg(all(target_os = "linux", feature = "native-ai-context-portal"))]
    fn supports_ai_context_session_directory(&self) -> bool {
        self.startup_diagnostics
            .as_ref()
            .is_some_and(|p| p.profile.is_current())
    }

    #[cfg(all(target_os = "linux", feature = "native-ai-context-portal"))]
    fn stage_ai_context_session_directory(
        &mut self,
        generation: u64,
        path: std::path::PathBuf,
    ) -> bool {
        let Some(port) = self.startup_diagnostics.as_mut() else {
            return false;
        };
        let owner = crate::native_ai_context_open::Owner {
            window: generation,
            profile_revision: generation,
        };
        port.profile.is_current() && port.context_open.stage_directory(owner, path)
    }

    #[cfg(all(target_os = "linux", feature = "native-ai-context-portal"))]
    fn approve_ai_context_session_directory(&mut self, generation: u64) -> bool {
        let Some(port) = self.startup_diagnostics.as_mut() else {
            return false;
        };
        let owner = crate::native_ai_context_open::Owner {
            window: generation,
            profile_revision: generation,
        };
        port.profile.is_current() && port.context_open.approve_directory(owner)
    }

    #[cfg(all(target_os = "linux", feature = "native-ai-context-durable"))]
    fn supports_ai_context_durable_directory(&self) -> bool {
        self.supports_ai_context_session_directory()
    }

    #[cfg(all(target_os = "linux", feature = "native-ai-context-durable"))]
    fn save_ai_context_durable_directory(&mut self, generation: u64) -> bool {
        let Some(port) = self.startup_diagnostics.as_mut() else {
            return false;
        };
        let owner = crate::native_ai_context_open::Owner {
            window: generation,
            profile_revision: generation,
        };
        port.context_open.save_directory(&port.profile, owner)
    }

    #[cfg(all(target_os = "linux", feature = "native-ai-context-durable"))]
    fn revoke_ai_context_durable_directory(&mut self) -> bool {
        let Some(port) = self.startup_diagnostics.as_mut() else {
            return false;
        };
        port.context_open.revoke_directory(&port.profile)
    }

    #[cfg(all(target_os = "linux", feature = "native-ai-context-portal"))]
    fn supports_ai_context_open(&self) -> bool {
        self.startup_diagnostics.is_some()
    }

    #[cfg(all(target_os = "linux", feature = "native-ai-context-portal"))]
    fn begin_ai_context_open(
        &mut self,
        generation: u64,
    ) -> datazen_ui_api::native_ai_profiles::ContextOpenStatus {
        use datazen_ui_api::native_ai_profiles::ContextOpenStatus::*;
        let Some(port) = self.startup_diagnostics.as_mut() else {
            return Refused;
        };
        let owner = crate::native_ai_context_open::Owner {
            window: generation,
            profile_revision: generation,
        };
        if port
            .context_open
            .begin(&port.profile, owner, String::new())
            .is_ok()
        {
            Pending
        } else {
            Refused
        }
    }

    #[cfg(all(target_os = "linux", feature = "native-ai-context-portal"))]
    fn poll_ai_context_open(
        &mut self,
        generation: u64,
    ) -> datazen_ui_api::native_ai_profiles::ContextOpenStatus {
        use crate::native_ai_context_portal::Outcome;
        use datazen_ui_api::native_ai_profiles::ContextOpenStatus::*;
        let Some(port) = self.startup_diagnostics.as_mut() else {
            return Refused;
        };
        let owner = crate::native_ai_context_open::Owner {
            window: generation,
            profile_revision: generation,
        };
        if !port.context_open.owned_by(owner) {
            return Refused;
        }
        match port.context_open.poll(&port.profile, owner) {
            Some(Outcome::Accepted) => Accepted,
            Some(Outcome::Cancelled) => Cancelled,
            Some(_) => Refused,
            None if port.context_open.owned_by(owner) => Pending,
            None => Refused,
        }
    }

    #[cfg(all(target_os = "linux", feature = "native-ai-context-portal"))]
    fn retire_ai_context_open(&mut self, generation: u64) {
        if let Some(port) = self.startup_diagnostics.as_mut() {
            let owner = crate::native_ai_context_open::Owner {
                window: generation,
                profile_revision: generation,
            };
            if port.context_open.owned_by(owner) {
                port.context_open.retire();
            }
            port.context_open.retire_directories(owner);
        }
    }

    fn supports_local_model_actions(&self) -> bool {
        cfg!(all(
            target_os = "linux",
            feature = "native-ai-local-model-actions"
        ))
    }

    fn begin_local_model_action(
        &mut self,
        action: datazen_ui_api::native_ai_profiles::LocalModelAction,
    ) -> Option<datazen_ui_api::native_ai_profiles::LocalModelDelivery> {
        if !self.supports_local_model_actions() {
            return None;
        }
        crate::ai_profiles::begin_local_model_action(action)
    }

    fn supports_native_ai_profiles(&self) -> bool {
        true
    }

    #[cfg(any(
        all(target_os = "linux", feature = "native-settings-skill-inventory"),
        target_os = "macos"
    ))]
    fn supports_native_skill_inventory(&self) -> bool {
        true
    }

    #[cfg(any(
        all(target_os = "linux", feature = "native-settings-skill-inventory"),
        target_os = "macos"
    ))]
    fn begin_native_skill_inventory(
        &self,
        settings: datazen_ui_api::AiSkillsSettings,
    ) -> Option<std::sync::mpsc::Receiver<Result<Vec<datazen_ui_api::AiSkillSummary>, ()>>> {
        crate::settings::skill_inventory::begin(settings)
    }

    fn read_native_ai_profiles(&self) -> datazen_ui_api::native_ai_profiles::NativeAiProfiles {
        self.ai_profiles.profiles()
    }

    fn edit_native_ai_profiles(
        &mut self,
        edit: datazen_ui_api::native_ai_profiles::NativeAiProfileEdit,
    ) -> datazen_ui_api::native_ai_profiles::NativeAiProfiles {
        self.ai_profiles.edit(edit)
    }

    fn supports_native_ai_memory_management(&self) -> bool {
        true
    }

    fn create_native_ai_memory(
        &mut self,
        input: datazen_ui_api::AiMemoryCreateInput,
    ) -> Result<datazen_ui_api::AiMemoryEntry, String> {
        self.ai_memories
            .create(input)
            .map_err(|_| "Could not save the local AI memory.".to_owned())
    }

    fn read_native_ai_memories(
        &self,
        params: &datazen_ui_api::AiMemoryListParams,
    ) -> Result<datazen_ui_api::AiMemoryPage, String> {
        self.ai_memories
            .list(params)
            .map_err(|_| "Could not read local AI memories.".to_owned())
    }

    fn read_native_ai_org_memories(
        &self,
        limit: u64,
        _offset: u64,
    ) -> Result<datazen_ui_api::AiMemoryPage, String> {
        Ok(datazen_ui_api::AiMemoryPage {
            entries: Vec::new(),
            total: 0,
            limit: limit.clamp(1, 200),
            offset: 0,
        })
    }

    fn read_native_ai_memory_stats(&self) -> Result<datazen_ui_api::AiMemoryStats, String> {
        self.ai_memories
            .stats()
            .map_err(|_| "Could not read local AI memory statistics.".to_owned())
    }

    fn update_native_ai_memory(
        &mut self,
        id: &str,
        patch: datazen_ui_api::AiMemoryUpdateInput,
    ) -> Result<datazen_ui_api::AiMemoryEntry, String> {
        self.ai_memories
            .update(id, patch)
            .map_err(|_| "Could not update the local AI memory.".to_owned())
    }

    fn confirm_native_ai_memory(
        &mut self,
        id: &str,
    ) -> Result<datazen_ui_api::AiMemoryEntry, String> {
        self.ai_memories
            .confirm(id)
            .map_err(|_| "Could not confirm the local AI memory.".to_owned())
    }

    fn reject_native_ai_memory(
        &mut self,
        id: &str,
    ) -> Result<datazen_ui_api::AiMemoryEntry, String> {
        self.ai_memories
            .reject(id)
            .map_err(|_| "Could not reject the local AI memory.".to_owned())
    }

    fn delete_native_ai_memory(&mut self, id: &str) -> Result<bool, String> {
        self.ai_memories
            .delete(id)
            .map_err(|_| "Could not delete the local AI memory.".to_owned())
    }

    fn export_native_ai_memories(
        &self,
        format: &str,
        status: Option<datazen_ui_api::AiMemoryStatus>,
    ) -> Result<String, String> {
        self.ai_memories
            .export(format, status)
            .map_err(|_| "Could not export local AI memories.".to_owned())
    }

    fn save_native_ai_memory_export(
        &mut self,
        path: std::path::PathBuf,
        contents: String,
    ) -> Result<(), String> {
        self.ai_memories
            .save_export(&path, &contents)
            .map_err(|_| "Could not save the local AI memory export.".to_owned())
    }

    fn read_native_ai_tool_bridge_settings(
        &self,
    ) -> Result<datazen_ui_api::native_ai_profiles::NativeAiToolBridgeSettings, String> {
        native_ai_workflow_tool_settings::read(self)
    }

    fn supports_native_ai_tool_bridge(&self) -> bool {
        true
    }

    fn set_native_ai_workflow_tool(
        &mut self,
        workflow_id: &str,
        enabled: bool,
    ) -> Result<datazen_ui_api::native_ai_profiles::NativeAiToolBridgeSettings, String> {
        native_ai_workflow_tool_settings::set(self, workflow_id, enabled)
    }

    fn set_native_ai_plugin_tool(
        &mut self,
        plugin_id: &str,
        enabled: bool,
    ) -> Result<datazen_ui_api::native_ai_profiles::NativeAiToolBridgeSettings, String> {
        native_ai_workflow_tool_settings::set_plugin(self, plugin_id, enabled)
    }

    fn check_native_ai_workflow_history(&self, connection_id: &str) -> Result<(), String> {
        let live = self.session.lock().is_ok_and(|session| {
            session.is_open() && session.connection.as_deref() == Some(connection_id)
        });
        if live
            && self
                .ai_profiles
                .profiles()
                .is_ok_and(|settings| !settings.profiles.is_empty())
        {
            return Ok(());
        }
        Err("Open a live connection and configure a model to use this history.".into())
    }
}
