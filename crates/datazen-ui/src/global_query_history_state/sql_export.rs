//! Visible-row selection and explicitly chosen SQL file export.
use super::GlobalQueryHistoryState;
use crate::components::history::{
    global_query_history_dialog::{visible_entries, visible_rows},
    history_query::{build_sql_export_from_rows, export_file_name},
};
use crate::state_def::AppState;
use datazen_ui_api::AdapterJob;
use rune::{FileDialogOptions, Tx};

impl GlobalQueryHistoryState {
    pub(super) fn toggle_visible(&mut self, id: Option<String>) {
        let entries = &self.vm.page.entries;
        let status = self.vm.query.status;
        let selected = &mut self.vm.selected;
        let visible = || visible_rows(entries, status).map(|r| r.record.id.as_str());
        if let Some(id) = id {
            if !visible().any(|v| v == id.as_str()) {
                return;
            }
            if selected.contains(&id) {
                selected.retain(|v| v != &id);
            } else {
                selected.push(id);
            }
        } else if visible().all(|id| selected.iter().any(|v| v.as_str() == id)) {
            selected.retain(|id| !visible().any(|v| v == id.as_str()));
        } else {
            for id in visible() {
                if !selected.iter().any(|v| v.as_str() == id) {
                    selected.push(id.to_owned());
                }
            }
        }
    }

    pub(super) fn export_snapshot(&self) -> Option<(usize, String)> {
        let rows =
            visible_entries(&self.vm).filter(|row| self.vm.selected.contains(&row.record.id));
        let exported = build_sql_export_from_rows(rows, None);
        (exported.0 != 0).then_some(exported)
    }
}

impl AppState {
    // SQL file saves share one host delivery channel with history exports.
    pub(crate) fn next_sql_export_id(&mut self) -> Option<u64> {
        let serial = &mut self.global_query_history.export_serial;
        *serial = serial.checked_add(1)?;
        Some(*serial)
    }

    pub(super) fn begin_history_export(&mut self, epoch: u64, serial: u64, title: &str, tx: &mut Tx) {
        if !self.history_epoch_active(epoch) || !self.desktop.supports_history_sql_export() {
            return;
        }
        let h = &mut self.global_query_history;
        if h.export_serial != serial
            || h.picking.is_some()
            || h.saving.is_some()
            || h.clear.is_some()
            || h.vm.loading
        {
            return;
        }
        let Some((count, body)) = h.export_snapshot() else {
            return;
        };
        let Some(id) = self.next_sql_export_id() else {
            return;
        };
        let h = &mut self.global_query_history;
        h.picking = Some(id);
        h.vm.notice = None;
        h.vm.notice_key = None;
        h.vm.exported_count = None;
        let options = FileDialogOptions {
            title: title.to_owned(),
            file_name: Some(export_file_name(count)),
            ..Default::default()
        }
        .filter("SQL", &["sql"]);
        tx.save_file(options, move |s: &mut AppState, answer, _| {
            if !s.history_epoch_active(epoch) || s.global_query_history.picking != Some(id) {
                return;
            }
            let h = &mut s.global_query_history;
            h.picking = None;
            match answer {
                Ok(Some(destination)) => {
                    if s.desktop.begin_job(AdapterJob::SaveHistorySql {
                        export_id: id,
                        body,
                        destination,
                    }) {
                        h.saving = Some((id, count));
                    } else {
                        h.vm.notice_key = Some("common.exportFailed");
                    }
                }
                Ok(None) => {}
                Err(_) => h.vm.notice_key = Some("common.exportFailed"),
            }
        });
    }

    pub(crate) fn finish_global_history_export(&mut self, id: u64, result: Result<(), String>) {
        if !self.global_query_history_active() {
            return;
        }
        let h = &mut self.global_query_history;
        let Some((saving_id, count)) = h.saving else {
            return;
        };
        if saving_id != id {
            return;
        }
        h.saving = None;
        if result.is_ok() {
            h.vm.exported_count = Some(count);
        } else {
            h.vm.notice_key = Some("common.exportFailed");
        }
    }
}
