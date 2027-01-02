use super::*;
use crate::ui::button::{self, KeyedButton};
use crate::ui::typography::KitText;
use crate::{i18n::t, native_query_close::CloseTarget};
use datazen_ui_api::AdapterJob;
use rune::{El, FileDialogOptions};
use std::path::Path;

#[derive(Default)]
pub(super) struct Unsaved {
    pub(super) saved: HashMap<u32, String>,
    pending: Option<Request>,
    epoch: u64,
}

#[derive(Default)]
struct Request {
    target: Option<CloseTarget>,
    return_focus: Option<String>,
    discarded: HashMap<u32, String>,
    tab: u32,
    sql: String,
    saving: Option<u64>,
    failed: bool,
    file_path: Option<std::path::PathBuf>,
}

impl AppState {
    pub(crate) fn query_text(&self, id: u32) -> Option<&str> {
        let tabs = &self.query.query_editor_tabs;
        if self.query.active_editor.owner == Some(id) {
            Some(self.query.active_editor.sql.doc())
        } else {
            Some(tabs.parked.get(&id)?.sql.doc())
        }
    }

    pub(crate) fn remember_saved_query(&mut self, sql: &str) {
        if let Some(id) = self.query.active_editor.owner {
            if self.query.active_editor.sql.doc() == sql
                || self.query.active_editor.sql.doc().trim() == sql
            {
                self.query
                    .query_editor_tabs
                    .unsaved
                    .saved
                    .insert(id, self.query.active_editor.sql.doc().to_owned());
            }
        }
    }

    pub(crate) fn query_has_saved_baseline(&self, id: u32) -> bool {
        self.query.query_editor_tabs.unsaved.saved.contains_key(&id)
    }

    pub(crate) fn unsaved_query(&self, id: u32) -> bool {
        self.query_text(id).is_some_and(|doc| {
            self.query
                .query_editor_tabs
                .unsaved
                .saved
                .get(&id)
                .map_or_else(|| !doc.trim().is_empty(), |saved| doc != saved)
        })
    }

    pub(crate) fn unsaved_close_active(&self) -> bool {
        self.query.query_editor_tabs.unsaved.pending.is_some()
    }

    pub(crate) fn ask_before_discard(
        &mut self,
        target: CloseTarget,
        return_focus: Option<String>,
    ) -> bool {
        if self.unsaved_close_active() {
            return true;
        }
        let mut request = Request {
            target: Some(target),
            return_focus,
            ..Default::default()
        };
        if !self.next_unsaved(&mut request) {
            return false;
        }
        self.dismiss_query_point_menus();
        self.query.query_editor_tabs.unsaved.pending = Some(request);
        true
    }

    fn next_unsaved(&mut self, request: &mut Request) -> bool {
        let Some(target) = &request.target else {
            return false;
        };
        let Some(tab) = self.tabs.tabs().iter().find(|tab| {
            tab.kind == TabKind::Query
                && match target {
                    CloseTarget::Window => true,
                    CloseTarget::Tabs(ids) => ids.contains(&tab.id),
                }
                && self.unsaved_query(tab.id)
                && request.discarded.get(&tab.id).map(String::as_str) != self.query_text(tab.id)
        }) else {
            return false;
        };
        request.tab = tab.id;
        request.sql = self.query_text(tab.id).unwrap_or_default().to_owned();
        request.failed = false;
        request.file_path = None;
        request.saving = None;
        self.query.query_editor_tabs.unsaved.epoch =
            self.query.query_editor_tabs.unsaved.epoch.wrapping_add(1);
        true
    }

    fn continue_close(&mut self, mut request: Request, tx: &mut Tx) {
        if self.next_unsaved(&mut request) {
            self.query.query_editor_tabs.unsaved.pending = Some(request);
            return;
        }
        match request.target {
            None => self.query_file_notice("hub.fileSaved"),
            Some(CloseTarget::Window) => tx.close_window(),
            Some(CloseTarget::Tabs(ids)) => {
                if ids.iter().any(|id| self.native_query_running_in(*id)) {
                    return;
                }
                let route = self.active;
                for id in ids {
                    self.close_tab_now(id);
                }
                self.active = route;
                crate::views::focus_after_tab_close(self, tx, tx.by_keys());
            }
        }
    }

    fn query_file_notice(&mut self, key: &'static str) {
        self.query_action_notice(crate::i18n::with_language(self.builtin_language(), || {
            t(key)
        }));
    }

    pub(crate) fn finish_query_file_save(&mut self, id: u64, success: bool, tx: &mut Tx) {
        let close = &mut self.query.query_editor_tabs.unsaved;
        let Some(pending) = close.pending.as_mut().filter(|r| r.saving == Some(id)) else {
            return;
        };
        pending.saving = None;
        if !success && pending.target.is_none() {
            close.pending = None;
            self.query_file_notice("query.close.failed");
            return;
        }
        if !success {
            pending.failed = true;
            return;
        }
        let Some(mut request) = close.pending.take() else {
            return;
        };
        close
            .saved
            .insert(request.tab, std::mem::take(&mut request.sql));
        if let Some(path) = request.file_path.take() {
            self.hub.record_file(request.tab, path);
        }
        self.continue_close(request, tx);
    }

    pub(crate) fn save_query_file(&mut self, tx: &mut Tx) {
        if self.unsaved_close_active()
            || !self.has_query_shortcut_context()
            || self.query.active_editor.sql.doc().trim().is_empty()
            || self.query.active_editor.sql.composition().is_some()
            || !self
                .query_editor_viewport()
                .is_some_and(|owner| owner.owns_current_query(self))
        {
            return;
        }
        let Some(tab) = self.query.active_editor.owner else {
            return;
        };
        self.query.query_editor_tabs.unsaved.pending = Some(Request {
            tab,
            sql: self.query.active_editor.sql.doc().to_owned(),
            ..Default::default()
        });
        self.save_before_close(tx);
    }

    fn save_before_close(&mut self, tx: &mut Tx) {
        let Some(id) = self.next_sql_export_id() else {
            return;
        };
        let Some(request) = self.query.query_editor_tabs.unsaved.pending.as_mut() else {
            return;
        };
        request.failed = false;
        request.saving = Some(id);
        let options = FileDialogOptions {
            title: t("query.close.saveFile").into(),
            file_name: Some(format!("query-{}.sql", request.tab)),
            ..Default::default()
        }
        .filter("SQL", &["sql"]);
        tx.save_file(options, move |state: &mut AppState, answer, tx| {
            let Some(request) = state
                .query
                .query_editor_tabs
                .unsaved
                .pending
                .as_mut()
                .filter(|r| r.saving == Some(id))
            else {
                return;
            };
            match answer {
                Ok(None) if request.target.is_none() => {
                    state.query.query_editor_tabs.unsaved.pending = None
                }
                Ok(None) => request.saving = None,
                Err(_) => state.finish_query_file_save(id, false, tx),
                Ok(Some(destination)) => {
                    let path = if destination.extension().is_none() {
                        destination.with_extension("sql")
                    } else {
                        destination.clone()
                    };
                    let path = request.file_path.insert(path);
                    if state.desktop.supports_history_sql_export() {
                        if state.desktop.begin_job(AdapterJob::SaveHistorySql {
                            export_id: id,
                            body: request.sql.clone(),
                            destination,
                        }) {
                            return;
                        }
                        state.finish_query_file_save(id, false, tx);
                    } else {
                        let ok = state.workspace.session().is_some()
                            && state.connection.desktop_connection.is_none()
                            && save_demo_sql(path, &request.sql).is_ok();
                        state.finish_query_file_save(id, ok, tx);
                    }
                }
            }
        });
    }
}

fn save_demo_sql(destination: &Path, sql: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(destination)?;
    let result = file.write_all(sql.as_bytes()).and_then(|_| file.sync_all());
    if result.is_err() {
        drop(file);
        let _ = std::fs::remove_file(destination);
    }
    result
}

#[derive(Clone, Copy)]
enum Action {
    Cancel,
    Discard,
    Save,
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    use crate::ui::{
        dialog::{on_activate, Dialog},
        kit::kit,
    };
    use rune_kit::ButtonVariant;

    let close = &state.query.query_editor_tabs.unsaved;
    let Some(request) = &close.pending else {
        return;
    };
    if request.target.is_none() {
        return;
    }
    let Some((index, tab)) = state
        .tabs
        .tabs()
        .iter()
        .enumerate()
        .find(|(_, tab)| tab.id == request.tab)
    else {
        return;
    };
    let epoch = close.epoch;
    let session = state.query.query_editor_tabs.tab_session.clone();
    let answer = move |action: Action| {
        let session = session.clone();
        move |state: &mut AppState, tx: &mut Tx| {
            let tabs = &mut state.query.query_editor_tabs;
            if !Rc::ptr_eq(&session, &tabs.tab_session) || tabs.unsaved.epoch != epoch {
                return;
            }
            if tabs
                .unsaved
                .pending
                .as_ref()
                .is_none_or(|r| r.saving.is_some())
            {
                return;
            }
            if matches!(action, Action::Save) {
                state.save_before_close(tx);
                return;
            }
            let Some(mut request) = tabs.unsaved.pending.take() else {
                return;
            };
            if matches!(action, Action::Cancel) {
                if let Some(opener) = request.return_focus {
                    tx.focus(opener, tx.by_keys());
                }
                return;
            }
            request
                .discarded
                .insert(request.tab, std::mem::take(&mut request.sql));
            state.continue_close(request, tx);
        }
    };
    let k = kit(dark);
    let busy = request.saving.is_some();
    let button = |key: &'static str, label, variant, action| {
        let handler = answer(action);
        let control = button::large(t(label), variant)
            .disabled(busy)
            .build_keyed(k, key);
        on_activate(control, key.to_owned(), handler)
    };
    let prompt = t("query.close.message")
        .replace("{index}", &(index + 1).to_string())
        .replace("{name}", &state.resource_title(tab));
    let mut dialog = Dialog::new("unsaved-query-dialog", t("query.close.title"))
        .open_at(epoch)
        .width(460.0)
        .fit()
        .child(k.muted_text(prompt, k.ty.body).wrap().w_full());
    if request.failed {
        dialog = dialog.child(
            k.error_text(t("query.close.failed"), k.ty.body)
                .key("unsaved-query-error")
                .wrap()
                .w_full(),
        );
    }
    dialog
        .footer(button(
            "unsaved-query-cancel",
            "common.cancel",
            ButtonVariant::Ghost,
            Action::Cancel,
        ))
        .footer(button(
            "unsaved-query-discard",
            "common.discard",
            ButtonVariant::Outline,
            Action::Discard,
        ))
        .footer(button(
            "unsaved-query-save",
            "common.save",
            ButtonVariant::Submit,
            Action::Save,
        ))
        .on_close_tx_with_focused_enter(answer(Action::Cancel))
        .build(k, layer);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_only_a_selection_does_not_mark_the_document_saved() {
        let mut state = AppState::default();
        let id = state.open_query_tab("query").unwrap();
        state.query.active_editor.sql.insert("SELECT 1; SELECT 2;");
        state.remember_saved_query("SELECT 1;");
        assert!(state.unsaved_query(id));
        state.remember_saved_query("SELECT 1; SELECT 2;");
        assert!(!state.unsaved_query(id));
        state.query.active_editor.sql.insert(" SELECT 3;");
        assert!(state.unsaved_query(id));
        state.open_query_tab("other").unwrap();
        assert!(state.unsaved_query(id));
        assert!(state.select_tab(id));
        assert!(state.query.active_editor.sql.undo());
        assert!(!state.unsaved_query(id));
        assert!(state.close_tab(id));
    }

    #[test]
    fn file_saved_notice_is_distinct_from_the_favorites_tab() {
        use datazen_ui_api::BuiltinLanguage::{English, SimplifiedChinese};
        for (language, tab, notice) in [
            (SimplifiedChinese, "收藏", "SQL 文件已保存"),
            (English, "Saved", "SQL file saved"),
        ] {
            crate::i18n::with_language(language, || {
                assert_eq!(t("hub.saved"), tab);
                assert_eq!(t("hub.fileSaved"), notice);
            });
        }
    }

    #[test]
    fn closing_a_window_checks_parked_documents() {
        let mut state = AppState::default();
        let parked = state.open_query_tab("same").unwrap();
        state.query.active_editor.sql.insert("SELECT 1");
        state.open_query_tab("same").unwrap();
        assert_eq!(
            state.native_close_request(&mut Tx::default()),
            rune::CloseResponse::Defer
        );
        let request = state
            .query
            .query_editor_tabs
            .unsaved
            .pending
            .as_ref()
            .unwrap();
        assert!(matches!(request.target, Some(CloseTarget::Window)));
        assert_eq!(request.tab, parked);
        assert_eq!(request.sql, "SELECT 1");
    }
}
