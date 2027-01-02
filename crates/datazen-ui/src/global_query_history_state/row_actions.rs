//! Actions on an exact visible history entry: reopen, favorite and delete.
use crate::components::history::global_query_history_dialog::{visible_entries, GlobalHistoryEntry};
use crate::{state_def::AppState, types::Section};
use datazen_ui_api::AdapterJob;

const HISTORY_PROFILE_UNAVAILABLE: &str = "query.historyOpenConnectionUnavailable";
const HISTORY_TARGET_UNSUPPORTED: &str = "query.historyOpenTargetUnsupported";

fn history_schema_supported(row: &GlobalHistoryEntry) -> bool {
    // A Native query draft cannot pin a schema except for the already-supported
    // explicit SQLite main/main case. Never fall back to an unpinned draft.
    row.schema
        .as_deref()
        .is_none_or(|schema| schema == "main" && row.record.database.as_deref() == Some("main"))
}

impl AppState {
    pub(super) fn open_history_row(&mut self, epoch: u64, id: String) {
        if !self.history_epoch_active(epoch) || self.connect_loading.is_some() {
            return;
        }
        let h = &self.global_query_history;
        if h.clear.is_some() || h.vm.loading {
            return;
        }
        let Some(row) = visible_entries(&h.vm).find(|r| r.record.id == id).cloned() else {
            return;
        };
        let blocked = match self.visible_profile(&row.connection_id) {
            None => Some(HISTORY_PROFILE_UNAVAILABLE),
            Some(c)
                if c.uses_kv_workbench()
                    || !history_schema_supported(&row)
                    || row.record.database.as_deref().is_some_and(|database| {
                        self.file_catalog(&c.engine)
                            .is_some_and(|file| database != file.name)
                    }) =>
            {
                Some(HISTORY_TARGET_UNSUPPORTED)
            }
            Some(_) => None,
        };
        if let Some(message) = blocked {
            self.global_query_history.vm.notice_key = Some(message);
            return;
        }

        if self.desktop_connection.as_deref() == Some(row.connection_id.as_str())
            && self.native_kv.is_none()
        {
            if self.open_history_editor(row) {
                self.close_global_query_history();
            } else {
                self.global_query_history.vm.notice_key = Some(HISTORY_TARGET_UNSUPPORTED);
            }
            return;
        }
        self.open_connection(&row.connection_id);
        if let Some(generation) = self.connect_loading {
            self.global_query_history.pending_open = Some((generation, row));
            self.close_global_query_history();
        }
    }

    fn open_history_editor(&mut self, row: GlobalHistoryEntry) -> bool {
        let database = row.record.database.as_deref();
        let mut target = self.desktop.native_query_database_context();
        if let Some(context) = target.as_mut() {
            if context.current.connection_id != row.connection_id {
                return false;
            }
            if let Some(database) = database {
                if !context.choices.iter().any(|choice| choice == database) {
                    return false;
                }
                context.current.database = database.to_owned();
            }
        }
        if !history_schema_supported(&row) {
            return false;
        }
        let Some(tab) = self.open_query_tab("Query") else {
            return false;
        };
        if let Some(context) = target {
            self.query_database_targets.insert(tab, context.current);
        }
        self.sql = crate::sql_editor::SqlEditor::from_doc(row.record.sql);
        self.active = Section::Workspace;
        true
    }

    pub(crate) fn finish_history_row_open(
        &mut self,
        generation: u32,
        connection_id: &str,
        success: bool,
    ) -> bool {
        if self
            .global_query_history
            .pending_open
            .as_ref()
            .is_none_or(|(g, _)| *g != generation)
        {
            return false;
        }
        let Some((_, row)) = self.global_query_history.pending_open.take() else {
            return false;
        };
        success
            && self.active == Section::Workspace
            && row.connection_id == connection_id
            && self.open_history_editor(row)
    }

    pub(super) fn delete_history_row(&mut self, epoch: u64, id: String) {
        if !self.history_epoch_active(epoch) {
            return;
        }
        let h = &mut self.global_query_history;
        if h.clear.is_some()
            || h.deleting.is_some()
            || h.vm.loading
            || !visible_entries(&h.vm).any(|r| r.record.id == id)
        {
            return;
        }
        let Some(request) = h.row_serial.checked_add(1) else {
            return;
        };
        h.row_serial = request;
        if self.desktop.begin_job(AdapterJob::DeleteHistoryRow {
            request,
            id: id.clone(),
        }) {
            h.deleting = Some((request, epoch, id));
        } else {
            h.vm.notice_key = Some("query.historyLoadFailed");
        }
    }

    pub(crate) fn finish_history_row_delete(&mut self, request: u64, result: Result<u64, String>) {
        let h = &mut self.global_query_history;
        if !h.deleting.as_ref().is_some_and(|d| d.0 == request) {
            return;
        }
        let Some((_, epoch, id)) = h.deleting.take() else {
            return;
        };
        if !self.global_query_history_active() {
            return;
        }
        if result.is_ok() {
            if self.history_epoch_active(epoch) {
                self.global_query_history.vm.selected.retain(|v| v != &id);
            }
            self.read_global_query_history();
        } else if self.history_epoch_active(epoch) {
            self.global_query_history.vm.notice_key = Some("query.historyLoadFailed");
        }
    }

    pub(super) fn favorite_history_row(&mut self, epoch: u64, id: String) {
        if !self.history_epoch_active(epoch) {
            return;
        }
        let h = &mut self.global_query_history;
        if h.clear.is_some() || h.favorited.contains(&id) {
            return;
        }
        let Some(row) = visible_entries(&h.vm).find(|r| r.record.id == id) else {
            return;
        };
        let name =
            h.vm.connections
                .iter()
                .find(|c| c.id == row.connection_id)
                .map_or(row.connection_id.as_str(), |c| c.name.as_str());
        let saved = self
            .desktop
            .save_favorite(&row.connection_id, name, &row.record.sql);
        h.vm.exported_count = None;
        h.vm.notice_key = Some(match saved {
            Ok(_) => {
                h.favorited.push(id);
                "query.historyFavoriteSaved"
            }
            Err(_) => "query.historyLoadFailed",
        });
    }
}
