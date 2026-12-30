//! Bind workspace actions to the current connection and dispatch their requests.
use super::*;

impl AppState {
    pub(crate) fn kv_can_handoff(&mut self) -> bool {
        self.native_kv.as_mut().is_none_or(|vm| {
            if vm.tools.request.is_some() {
                vm.edit_notice = Some(
                    "Wait for the pending Redis operation before switching connections.".into(),
                );
                return false;
            }
            // Leave the existing foreground (including a clean editor) intact
            // until the destination really opens; a failed open is not a switch.
            vm.can_change_view()
        })
    }

    pub(crate) fn kv_saved_delete_idle(&self) -> bool {
        self.native_kv
            .as_ref()
            .is_some_and(|vm| vm.lease_confirmed && vm.edit_request.is_none() && vm.draft.is_none())
    }

    pub(crate) fn kv_can_leave(&mut self) -> bool {
        self.native_kv.as_mut().is_none_or(KvWorkbench::can_leave)
    }

    pub(crate) fn bind_kv_workspace(
        &mut self,
        is_kv: bool,
        id: &str,
        open_generation: u32,
    ) -> Option<KvRead> {
        // This is called only on the already generation-checked successful open.
        let lease = if is_kv {
            self.desktop.native_kv_lease_generation(id, open_generation)
        } else {
            None
        };
        string_search::retire(self);
        if let Some(mut previous) = self.native_kv.take() {
            if previous.lease_confirmed {
                previous.suspend_connection();
                self.parked_redis
                    .insert(previous.connection_id.clone(), previous);
            }
        }
        let previous = self.parked_redis.remove(id);
        if !is_kv {
            return None;
        }
        // The host only reuses this lease for an identical saved Redis config.
        // A retargeted profile gets a fresh workspace, including Recent Keys.
        let mut vm = previous
            .filter(|vm| Some(vm.session_generation) == lease)
            .unwrap_or_else(|| KvWorkbench::new(id.to_owned(), lease.unwrap_or(open_generation)));
        vm.commands = self.desktop.native_kv_console_commands();
        vm.lease_confirmed = lease.is_some();
        let request = vm.resume_connection();
        self.native_kv = Some(vm);
        request
    }

    pub(crate) fn reconcile_failed_kv_open(&mut self, id: &str) {
        if self.native_kv.as_ref().is_some_and(|vm| {
            vm.lease_confirmed
                && vm.connection_id == id
                && self.desktop_connection.as_deref() == Some(id)
                && self.navigator_value_search_session_generation == Some(vm.session_generation)
                && self.desktop.native_kv_foreground_generation(id) != Some(vm.session_generation)
        }) {
            self.clear_disconnected_workspace();
        }
    }

    pub(crate) fn forget_parked_redis(&mut self, id: &str) {
        if let Some(active) = self.native_kv.as_mut().filter(|vm| vm.connection_id == id) {
            active.overview_recent.suspend();
            active.overview_recent.clear();
        }
        if let Some(vm) = self.parked_redis.remove(id) {
            self.desktop.begin_job(AdapterJob::CloseKv {
                connection_id: vm.connection_id,
                session_generation: vm.session_generation,
            });
        }
    }

    pub(crate) fn kv_lease_generation(&self) -> Option<u32> {
        self.native_kv.as_ref().map(|vm| vm.session_generation)
    }

    pub(crate) fn close_kv_workbench(&mut self) {
        string_search::retire(self);
        if let Some(workbench) = self.native_kv.take() {
            self.desktop.begin_job(AdapterJob::CloseKv {
                connection_id: workbench.connection_id,
                session_generation: workbench.session_generation,
            });
        }
    }

    fn kv_request(&mut self, start: impl FnOnce(&mut KvWorkbench) -> Option<KvRead>) {
        if let Some(request) = self.native_kv.as_mut().and_then(start) {
            self.dispatch_kv(request);
        }
    }

    fn kv_ready_request(&mut self, start: impl FnOnce(&mut KvWorkbench) -> Option<KvRead>) {
        if self.connect_loading.is_none() {
            self.kv_request(start);
        }
    }

    pub(crate) fn kv_next_page(&mut self) {
        self.kv_request(KvWorkbench::next_page);
    }

    pub(super) fn kv_switch_db(&mut self, offset: isize) {
        let Some(vm) = self.native_kv.as_ref() else {
            return;
        };
        let Some(index) = vm.databases.iter().position(|n| Some(*n) == vm.db_index) else {
            return;
        };
        if let Some(new) = index
            .checked_add_signed(offset)
            .and_then(|idx| vm.databases.get(idx))
            .copied()
        {
            self.kv_choose_db(new);
        }
    }

    pub(crate) fn kv_choose_db(&mut self, db: u32) {
        self.kv_ready_request(|vm| {
            if !vm.databases.contains(&db) || vm.tools.request.is_some() || !vm.can_change_view() {
                return None;
            }
            vm.activate_database(db, true)
        });
    }

    pub(crate) fn retire_kv_database_picker(&mut self) {
        if let Some(vm) = self.native_kv.as_mut() {
            vm.retire_view();
        }
    }

    pub(super) fn kv_database_tab_action(
        &mut self,
        owner: (&str, u32),
        action: crate::views::panel_tab_bar::PanelTabAction,
    ) {
        use crate::views::panel_tab_bar::PanelTabAction;
        if self.connect_loading.is_some()
            || self.active != crate::types::Section::Workspace
            || self.desktop_connection.as_deref() != Some(owner.0)
            || self.navigator_value_search_session_generation != Some(owner.1)
        {
            return;
        }
        let Some(vm) = self.native_kv.as_mut().filter(|vm| vm.tab_owner() == owner) else {
            return;
        };
        match action {
            PanelTabAction::Select(id) => {
                if let Some(database) = vm
                    .database_tabs
                    .iter()
                    .find(|tab| tab.id == id)
                    .map(|tab| tab.database)
                {
                    self.kv_choose_db(database);
                }
            }
            PanelTabAction::Close(id) => {
                let closed = vm
                    .database_tabs
                    .iter()
                    .find(|tab| tab.id == id)
                    .map(|tab| (tab.database, tab.incarnation));
                let next = vm.close_database_tab(&id);
                let cleanup = closed.and_then(|(db, pane)| {
                    (!vm.database_tabs.iter().any(|tab| tab.id == id) && vm.pubsub.opened(db, pane))
                        .then(|| {
                            vm.pubsub.forget(db, pane);
                            let mut request = vm.request(KvReadKind::PubSubGroups {
                                pane,
                                action: KvPubSubAction::Close,
                            });
                            request.db_index = Some(db);
                            request
                        })
                });
                for request in cleanup.into_iter().chain(next) {
                    self.dispatch_kv(request);
                }
            }
            PanelTabAction::ContextMenu(_) => {}
        }
    }

    fn kv_search(&mut self, search: impl FnOnce(&mut KvWorkbench) -> Option<KvRead>) {
        if self.kv_can_leave() {
            self.kv_ready_request(search);
        }
    }

    pub(super) fn kv_apply_pattern(&mut self) {
        self.kv_search(|vm| {
            vm.pattern = match vm.filter.text.trim() {
                "" => "*",
                pattern => pattern,
            }
            .to_owned();
            vm.restart_scan()
        });
    }

    pub(super) fn kv_lookup_exact_key(&mut self) {
        self.kv_search(|vm| {
            let key = &vm.filter.text;
            if key.is_empty() || key.len() > 1024 || key.chars().any(char::is_control) {
                vm.scan_error = Some("Enter an exact key name between 1 and 1024 bytes.".into());
                return None;
            }
            let key = key.clone();
            vm.scan_error = None;
            Some(vm.select(key))
        });
    }

    pub(super) fn kv_adjust_scan(&mut self, change_type: bool) {
        self.kv_search(|vm| {
            if change_type {
                vm.key_type = vm.key_type.next();
            } else {
                vm.persistent = !vm.persistent;
            }
            vm.restart_scan()
        });
    }

    pub(super) fn kv_open_overview(&mut self) -> bool {
        if self.connect_loading.is_some() {
            return false;
        }
        let Some(vm) = self.native_kv.as_mut() else {
            return false;
        };
        if vm.tools.request.is_some() || !vm.can_change_view() {
            return false;
        }
        vm.set_overview_visible(true);
        let info = vm.next_overview();
        let recent = vm.load_overview_recent();
        for request in info.into_iter().chain(recent) {
            self.dispatch_kv(request);
        }
        true
    }

    pub(super) fn kv_refresh_overview(&mut self) {
        self.kv_ready_request(|vm| {
            if !vm.overview_visible || vm.overview_pending.is_some() || vm.scan_request.is_some() {
                return None;
            }
            vm.overview_result = None;
            if vm.databases.is_empty() && vm.scan_error.is_some() {
                vm.next_page()
            } else {
                vm.next_overview()
            }
        });
    }

    pub(super) fn kv_pubsub(&mut self, action: KvPubSubAction) {
        self.kv_ready_request(|vm| {
            let (db, pane) = vm.pubsub_pane()?;
            if vm.pubsub.operation_pending() {
                return None;
            }
            let mut request = vm.request(KvReadKind::PubSubGroups { pane, action });
            request.db_index = Some(db);
            vm.pubsub.start(request.clone(), (db, pane));
            Some(request)
        });
    }

    pub(super) fn kv_tool(&mut self, tool: KvTool) {
        self.kv_ready_request(|vm| {
            if vm.tools.request.is_some() || vm.overview_visible {
                return None;
            }
            if let KvTool::Console(command) = &tool {
                vm.tools.record_console(command);
            }
            let request = vm.request(KvReadKind::Tool(tool));
            vm.tools.request = Some(request.request_id);
            Some(request)
        });
    }

    pub(super) fn kv_toggle_tools(&mut self) {
        let already_open = self.native_kv.as_ref().is_some_and(|vm| vm.tools.open);
        self.kv_show_tools((!already_open).then_some(tools::Section::All));
    }

    pub(super) fn kv_show_slowlog(&mut self) {
        if self.connect_loading.is_some() || !self.kv_can_leave() {
            return;
        }
        let Some(vm) = self.native_kv.as_mut() else {
            return;
        };
        if vm.overview_visible
            || vm.pane.db_index.is_none()
            || vm.tools.request.is_some()
            || vm.slowlog_visible
        {
            return;
        }
        vm.retire_database_picker();
        vm.pane.collection_scan.cancel();
        vm.pane.list_pager.cancel();
        vm.tools.open = false;
        vm.slowlog_visible = true;
        self.kv_refresh_slowlog();
    }

    pub(super) fn kv_refresh_slowlog(&mut self) {
        self.kv_ready_request(KvWorkbench::start_slowlog);
    }

    pub(super) fn kv_show_tools(&mut self, section: Option<tools::Section>) -> bool {
        if !self.kv_can_leave() {
            return false;
        }
        let Some(vm) = self.native_kv.as_mut() else {
            return false;
        };
        if vm.tools.request.is_some() {
            return false;
        }
        if vm.tools.open != section.is_some()
            || section.is_some_and(|section| vm.tools.section != section)
        {
            vm.retire_database_picker();
        }
        if vm.slowlog_visible {
            vm.retire_slowlog();
        }
        if section.is_some() {
            vm.pane.collection_scan.cancel();
            vm.pane.list_pager.cancel();
        }
        vm.tools.open = section.is_some();
        if let Some(section) = section {
            vm.tools.change_section(section);
        }
        true
    }

    pub(super) fn kv_select(&mut self, key: String) {
        if self.kv_can_leave() {
            self.kv_request(|vm| Some(vm.select(key)));
        }
    }

    pub(crate) fn dispatch_kv(&mut self, request: KvRead) {
        if !self.desktop.begin_job(AdapterJob::ReadKv(request.clone())) {
            self.receive_kv(
                request,
                Err("The native key browser is unavailable.".into()),
            );
        }
    }

    pub(crate) fn receive_kv(&mut self, request: KvRead, result: Result<KvReply, String>) {
        let typed_create_succeeded = matches!(
            &result,
            Ok(KvReply::CreatedTypedKey(
                datazen_ui_api::native_kv::KvCreateKeyOutcome::Created
            ))
        ) && self.native_kv.as_ref().is_some_and(|vm| {
            vm.tab_owner() == (request.connection_id.as_str(), request.session_generation)
                && vm.pane.db_index == request.db_index
                && vm.tools.request == Some(request.request_id)
        }) && matches!(
            &request.kind,
            KvReadKind::Tool(KvTool::CreateTypedKey { .. })
        );
        let current_owner = self.desktop_connection.as_ref() == Some(&request.connection_id)
            && self.navigator_value_search_session_generation == Some(request.session_generation);
        let affects_counts = (typed_create_succeeded
            || result.is_ok()
                && matches!(
                    &request.kind,
                    KvReadKind::Tool(
                        KvTool::Import { .. }
                            | KvTool::CreateString { .. }
                            | KvTool::RenameKey { .. }
                            | KvTool::DeleteKey { .. }
                            | KvTool::DeleteMarked { .. }
                            | KvTool::Console(_)
                            | KvTool::ConsoleBatch(_)
                    )
                ))
            && current_owner;
        if affects_counts {
            crate::views::navigator::native_objects::refresh_counts(self);
        }
        let routes_current = self.active == crate::types::Section::Workspace
            && self.connect_loading.is_none()
            && current_owner;
        if let Some(workbench) = &mut self.native_kv {
            if !routes_current
                && matches!(request.kind, KvReadKind::OverviewDetail { .. })
                && workbench.tab_owner()
                    == (request.connection_id.as_str(), request.session_generation)
            {
                workbench.overview_recent.cancel();
            }
            let follow = workbench.receive(request, result);
            let load = routes_current
                .then(|| workbench.load_overview_recent())
                .flatten();
            for request in follow.into_iter().chain(load) {
                self.dispatch_kv(request);
            }
        }
    }

    pub(super) fn kv_begin_edit(&mut self, mode: EditMode, original: String) {
        if let Some(vm) = &mut self.native_kv {
            if self.connect_loading.is_some() {
                vm.edit_notice = Some("Wait for the pending connection to open.".into());
                return;
            }
            if !vm.pane.list_pager.browse_only() && !vm.pane.collection_scan.browsing {
                vm.begin_edit(mode, original);
            }
        }
    }

    pub(super) fn native_kv_edit_input(&mut self) -> &mut TextEdit {
        self.native_kv
            .as_mut()
            .and_then(|vm| vm.draft.as_mut())
            .map(|draft| &mut draft.value)
            .unwrap_or(&mut self.detached_input)
    }

    pub(super) fn kv_save(&mut self) {
        self.kv_request(KvWorkbench::submit);
    }

    pub(super) fn kv_discard(&mut self) {
        if let Some(vm) = &mut self.native_kv {
            if vm.edit_request.is_some() {
                return;
            }
            vm.draft = None;
            vm.edit_notice = None;
        }
    }
}
