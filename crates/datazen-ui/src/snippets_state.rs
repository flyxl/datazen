//! AppState method implementations.

#![allow(unused_imports)]
use crate::constants::*;
use crate::data_grid::DataGrid;
use crate::sql_editor::SqlEditor;
use crate::state_def::*;
use crate::types::{Section, TableView, Tool};
use crate::views::{next_connection, workflow_yaml};
use crate::{icons, splitter};
use datazen_ui_api::{
    AdapterDelivery, AdapterJob, Catalog, ColumnDraft, ColumnFilter, ColumnSort, ConnectionProfile,
    DashboardWidget, DesktopAdapter, MemoryWorkspace, ProgressSnapshot, QueryApi, Setting,
    SettingsApi, TabKind, TablePage, Tabs, UnimplementedAdapter, Workflow, WorkflowStepResult,
    WorkspaceApi, DESKTOP_NOT_IMPLEMENTED,
};
use rune::tok::{self, type_};
use rune::{
    col, oklch, row, text, text_input, App, AppSpec, Color, Cx, El, FileDialogOptions,
    FileDialogResult, Ime, Key, KeyEvent, TextEdit, Titlebar, Tx,
};

use crate::hooks::confirm_dialog::{ConfirmDialogHost, ConfirmDialogState, ConfirmOptionsVm};
use crate::{i18n::t, ui::confirm_dialog::ConfirmKind};
use datazen_ui_api::native_legacy_snippets::{Error, Outcome, Owner, Request};
use datazen_ui_api::Snippet;

/// Transient owner, not another snippet store. The exact row the user saw
/// cannot silently become a different row with the same saved name.
#[derive(Default)]
pub(crate) struct NativeSnippetDelete {
    confirm: ConfirmDialogState,
    target: Option<datazen_ui_api::Snippet>,
}

/// An ephemeral Add or row Edit draft. No storage operation until Save.
#[derive(Default)]
pub(crate) struct NativeSnippetAdd {
    pub(crate) open: bool,
    pub(crate) epoch: u64,
    pub(crate) name: TextEdit,
    pub(crate) edit_target: Option<datazen_ui_api::Snippet>,
    pub(crate) sql: TextEdit,
    pub(crate) description: TextEdit,
    pub(crate) open_help: Option<&'static str>,
    pub(crate) template_height: Option<f32>,
    pub(crate) error: Option<String>,
    pub(crate) may_refresh_after_error: bool,
    legacy: LegacyUi,
}

#[derive(Default)]
struct LegacyUi {
    serial: u64,
    pending: Option<LegacyPending>,
    inventory: Option<Vec<Snippet>>,
    list_recovery: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LegacyIntent {
    RefreshList,
    RefreshDraft,
    SaveDraft,
    Delete,
}

#[derive(Clone, Copy)]
struct LegacyPending {
    owner: Owner,
    intent: LegacyIntent,
}

pub(crate) fn mount_snippet_delete_confirmation(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let pending = &state.native_snippet_delete;
    if !state.on_editor_settings() || pending.target.is_none() || !pending.confirm.is_open() {
        return;
    }
    let id = pending.confirm.pending_id;
    ConfirmDialogHost::<AppState>::new(&pending.confirm)
        .settings_warning_style()
        .on_resolved(move |state, result| state.answer_snippet_delete(id, result))
        .build(dark, layer);
}

impl AppState {
    pub fn host_snippets(&self) -> Vec<datazen_ui_api::Snippet> {
        self.desktop
            .snippets()
            .unwrap_or_else(|_| self.workspace.snippets())
    }

    pub(crate) fn native_editor_snippets(&self) -> Vec<Snippet> {
        self.native_snippet_add
            .legacy
            .inventory
            .clone()
            .unwrap_or_else(|| self.host_snippets())
    }

    pub(crate) fn supports_async_snippets(&self) -> bool {
        self.desktop.supports_native_legacy_snippets()
    }

    pub(crate) fn native_snippets_busy(&self) -> bool {
        self.native_snippet_add.legacy.pending.is_some()
    }

    pub(crate) fn native_snippet_write_pending(&self) -> bool {
        self.native_snippet_add
            .legacy
            .pending
            .is_some_and(|pending| {
                pending.owner.ui_epoch == self.native_snippet_add.epoch
                    && pending.intent == LegacyIntent::SaveDraft
            })
    }

    pub(crate) fn native_snippet_list_recovery(&self) -> bool {
        self.supports_async_snippets() && self.native_snippet_add.legacy.list_recovery
    }

    pub(crate) fn refresh_native_snippets(&mut self, epoch: u64, draft: bool) {
        if !self.on_editor_settings()
            || self.native_snippet_add.epoch != epoch
            || self.native_snippet_add.open != draft
            || self.native_snippet_delete.confirm.is_open()
            || self.native_snippets_busy()
            || !(if draft {
                self.supports_async_snippets() && self.native_snippet_add.may_refresh_after_error
            } else {
                self.native_snippet_list_recovery()
            })
        {
            return;
        }
        let intent = if draft {
            LegacyIntent::RefreshDraft
        } else {
            LegacyIntent::RefreshList
        };
        self.begin_legacy_snippets(intent, Request::Refresh);
    }

    fn begin_legacy_snippets(&mut self, intent: LegacyIntent, request: Request) {
        if self.native_snippets_busy() {
            return;
        }
        let Some(serial) = self
            .native_snippet_add
            .legacy
            .serial
            .checked_add(1)
            .filter(|_| self.native_snippet_add.epoch != u64::MAX)
        else {
            self.show_legacy_snippet_error(intent, Error::Unavailable);
            return;
        };
        let owner = Owner {
            ui_epoch: self.native_snippet_add.epoch,
            operation_serial: serial,
        };
        self.native_snippet_add.legacy.serial = serial;
        match self.desktop.begin_native_legacy_snippets(owner, request) {
            Ok(()) => {
                self.native_snippet_add.legacy.pending = Some(LegacyPending { owner, intent })
            }
            Err(error) => self.show_legacy_snippet_error(intent, error),
        }
    }

    fn show_legacy_snippet_error(&mut self, intent: LegacyIntent, error: Error) {
        let key = match error {
            Error::Busy => "settings.nativeSnippet.busy",
            Error::Stale => "settings.nativeSnippet.refreshRequired",
            Error::Invalid => "settings.nativeSnippet.invalid",
            Error::TooLarge => "settings.nativeSnippet.tooLarge",
            Error::Unsupported | Error::Unavailable => "settings.nativeSnippet.unavailable",
        };
        let text = crate::i18n::with_language(self.builtin_language(), || t(key)).to_owned();
        let recoverable = matches!(error, Error::Busy | Error::Stale | Error::Unavailable);
        if matches!(intent, LegacyIntent::SaveDraft | LegacyIntent::RefreshDraft) {
            self.native_snippet_add.may_refresh_after_error =
                recoverable && self.native_snippet_add.edit_target.is_some();
            self.native_snippet_add.error = Some(text);
        } else {
            self.native_snippet_add.legacy.list_recovery = recoverable;
            self.snippet_error = Some(text);
        }
    }

    pub(crate) fn poll_native_legacy_snippets(&mut self) -> bool {
        // Drain even when the owning Settings route/form was retired.
        let Some(delivery) = self.desktop.poll_native_legacy_snippets() else {
            return false;
        };
        let Some(pending) = self.native_snippet_add.legacy.pending else {
            return false;
        };
        if pending.owner != delivery.owner {
            return false;
        }
        self.native_snippet_add.legacy.pending = None;
        let is_draft = matches!(
            pending.intent,
            LegacyIntent::RefreshDraft | LegacyIntent::SaveDraft
        );
        if !self.on_editor_settings()
            || pending.owner.ui_epoch != self.native_snippet_add.epoch
            || is_draft != self.native_snippet_add.open
        {
            // The worker owns the committed store result. Never apply this
            // completion or close/focus any newly mounted form.
            return true;
        }
        match (pending.intent, delivery.result) {
            (LegacyIntent::RefreshList, Ok(Outcome::Refreshed(inventory))) => {
                self.native_snippet_add.legacy.inventory = Some(inventory);
                self.native_snippet_add.legacy.list_recovery = false;
                self.snippet_error = None;
            }
            (LegacyIntent::RefreshDraft, Ok(Outcome::Refreshed(inventory))) => {
                self.native_snippet_add.legacy.inventory = Some(inventory);
                // Reload the list, never change a reviewed row's expected
                // snapshot or overwrite the user's unsaved editor text.
                let stale = self
                    .native_snippet_add
                    .edit_target
                    .as_ref()
                    .is_some_and(|expected| !self.is_current_snippet_edit(expected));
                if stale {
                    self.show_legacy_snippet_error(pending.intent, Error::Stale);
                } else {
                    self.native_snippet_add.may_refresh_after_error = false;
                    self.native_snippet_add.error = None;
                }
            }
            (
                LegacyIntent::SaveDraft,
                Ok(Outcome::Applied(inventory) | Outcome::Unchanged(inventory)),
            ) => {
                self.retire_native_snippet_add();
                self.native_snippet_add.legacy.inventory = Some(inventory);
                self.snippet_error = None;
            }
            (LegacyIntent::Delete, Ok(Outcome::Applied(inventory))) => {
                self.native_snippet_add.legacy.inventory = Some(inventory);
                self.native_snippet_add.legacy.list_recovery = false;
                self.snippet_error = None;
            }
            (intent, Err(error)) => self.show_legacy_snippet_error(intent, error),
            (intent, Ok(_)) => self.show_legacy_snippet_error(intent, Error::Unavailable),
        }
        true
    }

    pub(crate) fn open_native_snippet_add(&mut self) {
        self.begin_native_snippet_draft(None);
    }

    pub(crate) fn open_native_snippet_edit(&mut self, target: &datazen_ui_api::Snippet) {
        if !self.on_editor_settings()
            || self.native_snippet_add.open
            || self.native_snippet_delete.confirm.is_open()
            || self.native_snippets_busy()
        {
            return;
        }
        if self.is_current_snippet_edit(target) {
            self.begin_native_snippet_draft(Some(target.clone()));
        } else {
            self.snippet_error = Some(self.snippet_edit_stale_message());
        }
    }

    fn is_current_snippet_edit(&self, target: &datazen_ui_api::Snippet) -> bool {
        let mut matches = self
            .native_editor_snippets()
            .into_iter()
            .filter(|row| row.name == target.name);
        matches.next().as_ref() == Some(target) && matches.next().is_none()
    }

    fn is_current_snippet_delete(&self, target: &Snippet) -> bool {
        if self.supports_async_snippets() {
            self.is_current_snippet_edit(target)
        } else {
            self.host_snippets().contains(target)
        }
    }

    fn snippet_edit_stale_message(&self) -> String {
        crate::i18n::with_language(self.builtin_language(), || {
            t("settings.nativeSnippet.editStale")
        })
        .to_owned()
    }

    fn begin_native_snippet_draft(&mut self, target: Option<datazen_ui_api::Snippet>) {
        if !self.on_editor_settings()
            || self.native_snippet_add.open
            || self.native_snippet_delete.confirm.is_open()
            || self.native_snippets_busy()
        {
            return;
        }
        let Some(epoch) = self.native_snippet_add.epoch.checked_add(1) else {
            return;
        };
        let mut draft = NativeSnippetAdd {
            open: true,
            epoch,
            legacy: std::mem::take(&mut self.native_snippet_add.legacy),
            ..Default::default()
        };
        if let Some(target) = target {
            draft.name = TextEdit::new(target.name.clone());
            draft.sql = TextEdit::new(target.sql.clone());
            draft.description = TextEdit::new(
                target
                    .metadata
                    .as_ref()
                    .map(|metadata| metadata.description.clone())
                    .unwrap_or_default(),
            );
            draft.edit_target = Some(target);
        }
        self.snippet_error = None;
        self.native_snippet_add = draft;
    }

    pub(crate) fn close_native_snippet_add(&mut self, epoch: u64) {
        if self.native_snippet_add.epoch == epoch && !self.native_snippet_write_pending() {
            self.retire_native_snippet_add();
        }
    }

    pub(crate) fn retire_native_snippet_add(&mut self) {
        let mut legacy = std::mem::take(&mut self.native_snippet_add.legacy);
        legacy.inventory = None;
        if legacy.list_recovery {
            self.snippet_error = None;
        }
        legacy.list_recovery = false;
        self.native_snippet_add = NativeSnippetAdd {
            epoch: self.native_snippet_add.epoch.saturating_add(1),
            legacy,
            ..Default::default()
        };
    }

    pub(crate) fn submit_native_snippet_add(&mut self, epoch: u64) {
        let draft = &self.native_snippet_add;
        if !self.on_editor_settings()
            || !draft.open
            || draft.epoch != epoch
            || self.native_snippets_busy()
        {
            return;
        }
        let name = draft.name.text.trim().to_owned();
        let sql = draft.sql.text.trim().to_owned();
        let target = draft.edit_target.clone();
        let description = draft.description.text.trim().to_owned();
        let unchanged = target.as_ref().is_some_and(|target| {
            target.sql == draft.sql.text
                && target.name == draft.name.text
                && target
                    .metadata
                    .as_ref()
                    .map(|m| m.description.as_str())
                    .unwrap_or("")
                    == draft.description.text
        });
        if self.supports_async_snippets() {
            self.native_snippet_add.may_refresh_after_error = false;
            let keep_legacy_prefix = target.as_ref().is_some_and(|row| row.name == name);
            let error_key = if !keep_legacy_prefix
                && !datazen_ui_api::native_legacy_snippets::valid_settings_prefix(&name)
            {
                Some("query.snippets.prefixInvalid")
            } else if !keep_legacy_prefix
                && (self.native_editor_snippets().iter().any(|row| {
                    Some(row) != target.as_ref() && row.name.eq_ignore_ascii_case(&name)
                }) || crate::components::sql_editor::snippets::builtin_sql_snippets()
                    .iter()
                    .any(|row| row.prefix.eq_ignore_ascii_case(&name)))
            {
                Some("query.snippets.prefixDuplicate")
            } else if sql.is_empty() {
                Some("query.snippets.templateRequired")
            } else {
                None
            };
            if let Some(error_key) = error_key {
                self.native_snippet_add.error = Some(
                    crate::i18n::with_language(self.builtin_language(), || t(error_key)).to_owned(),
                );
                return;
            }
            let request = if let Some(expected) = target {
                if !self.is_current_snippet_edit(&expected) {
                    self.show_legacy_snippet_error(LegacyIntent::SaveDraft, Error::Stale);
                    return;
                }
                if unchanged {
                    self.retire_native_snippet_add();
                    return;
                }
                Request::EditSettings {
                    expected,
                    prefix: name,
                    sql,
                    description,
                }
            } else {
                Request::AddSettings {
                    prefix: name,
                    sql,
                    description,
                }
            };
            self.native_snippet_add.error = None;
            self.begin_legacy_snippets(LegacyIntent::SaveDraft, request);
            return;
        }
        // Do not apply a stale draft to a deleted or replaced record. The
        // current store keys edits by name, so the edit target isn't mutable.
        let result = if sql.is_empty() {
            Err(crate::i18n::with_language(self.builtin_language(), || {
                t("query.snippets.templateRequired")
            })
            .to_owned())
        } else if let Some(target) = target {
            if !self.is_current_snippet_edit(&target) {
                Err(self.snippet_edit_stale_message())
            } else if unchanged {
                Ok(()) // Closing an unchanged edit is not a write.
            } else {
                match self.desktop.update_snippet(&target.name, &sql) {
                    Err(error) if error == DESKTOP_NOT_IMPLEMENTED => {
                        self.workspace.update_snippet(&target.name, &sql)
                    }
                    result => result,
                }
            }
        } else {
            match self.desktop.save_snippet(&name, &sql) {
                Err(error) if error == DESKTOP_NOT_IMPLEMENTED => {
                    self.workspace.save_snippet(&name, &sql)
                }
                result => result,
            }
        };
        match result {
            Ok(()) => {
                self.snippet_error = None;
                self.retire_native_snippet_add();
            }
            Err(error) => self.native_snippet_add.error = Some(error),
        }
    }

    pub(crate) fn on_editor_settings(&self) -> bool {
        self.library_snippets()
            || (self.active == Section::Settings && self.settings_section() == "editor")
    }

    pub(crate) fn request_snippet_delete(&mut self, target: &datazen_ui_api::Snippet) {
        if !self.on_editor_settings()
            || self.native_snippet_add.open
            || self.native_snippet_delete.confirm.is_open()
            || self.native_snippets_busy()
            || !self.is_current_snippet_delete(target)
        {
            return;
        }
        // This is a pointer/key callback, outside the view's locale scope.
        let options = crate::i18n::with_language(self.builtin_language(), || ConfirmOptionsVm {
            title: t("query.snippets.deleteConfirmTitle").to_owned(),
            message: t("query.snippets.deleteConfirmMessage").replace("{prefix}", &target.name),
            kind: ConfirmKind::Warning,
            ..ConfirmOptionsVm::default()
        });
        self.native_snippet_delete.target = Some(target.clone());
        self.native_snippet_delete.confirm.open(options);
    }

    fn answer_snippet_delete(&mut self, id: u64, result: bool) {
        if !self.on_editor_settings() {
            return;
        }
        let Some(ok) = self.native_snippet_delete.confirm.answer(id, result) else {
            return;
        };
        let target = self.native_snippet_delete.target.take();
        if let Some(expected) = target.filter(|_| ok) {
            if self.supports_async_snippets() {
                if self.is_current_snippet_delete(&expected) {
                    self.snippet_error = None;
                    self.begin_legacy_snippets(LegacyIntent::Delete, Request::Delete { expected });
                } else {
                    self.show_legacy_snippet_error(LegacyIntent::Delete, Error::Stale);
                }
            } else if self.is_current_snippet_delete(&expected) {
                self.delete_snippet(&expected.name);
            }
        }
    }

    pub(crate) fn retire_snippet_delete_confirmation(&mut self) {
        let _ = self.native_snippet_delete.confirm.answer_pending(false);
        self.native_snippet_delete.target = None;
    }

    pub fn delete_snippet(&mut self, name: &str) {
        if self.supports_async_snippets() {
            return;
        }
        // T3: the host's file store first, the memory port's fallback.
        let deleted = match self.desktop.delete_snippet(name) {
            Ok(()) => Ok(()),
            Err(error) if error == DESKTOP_NOT_IMPLEMENTED => self.workspace.delete_snippet(name),
            Err(error) => Err(error),
        };
        if let Err(error) = deleted {
            self.snippet_error = Some(error);
        }
    }

    /// The favorites in force (T6): the host's root directory is the store;
    /// the demo process has none and the panel says so.
    pub fn host_favorites(&self) -> Vec<datazen_ui_api::FavoriteSpec> {
        self.desktop.favorites().unwrap_or_default()
    }

    /// Save the current query as a favorite (T6): the title from the form,
    /// the statement from the editor, the connection the live session holds.
    pub fn save_favorite_form(&mut self) {
        let title = self.favorite_title.text.trim().to_owned();
        let sql = self.sql.doc().to_owned();
        let connection = self.desktop_connection.clone().unwrap_or_default();
        let saved = match self.desktop.save_favorite(&connection, &title, &sql) {
            Ok(_) => Ok(()),
            Err(error) if error == DESKTOP_NOT_IMPLEMENTED => {
                Err("favorites need the live host".into())
            }
            Err(error) => Err(error),
        };
        match saved {
            Ok(()) => {
                self.favorite_error = None;
                self.favorite_title = TextEdit::new(String::new());
            }
            Err(error) => self.favorite_error = Some(error),
        }
    }

    /// Open a favorite into a query tab (T6).
    pub fn open_favorite(&mut self, index: usize) {
        let Some(favorite) = self.host_favorites().get(index).cloned() else {
            return;
        };
        self.active = Section::Workspace;
        if self.open_query_tab(&favorite.title).is_some() {
            self.sql = crate::sql_editor::SqlEditor::from_doc(&favorite.sql);
            self.remember_saved_query(&favorite.sql);
        }
    }

    /// Rename a favorite to the form's title (T6): the title moves, the file
    /// does not — that is the host store's own semantics.
    pub fn rename_favorite_row(&mut self, index: usize) {
        let Some(favorite) = self.host_favorites().get(index).cloned() else {
            return;
        };
        let title = self.favorite_title.text.trim().to_owned();
        if title.is_empty() {
            self.favorite_error = Some("a favorite needs a title".into());
            return;
        }
        let renamed = match self.desktop.rename_favorite(&favorite.id, &title) {
            Ok(()) => Ok(()),
            Err(error) if error == DESKTOP_NOT_IMPLEMENTED => {
                Err("favorites need the live host".into())
            }
            Err(error) => Err(error),
        };
        match renamed {
            Ok(()) => self.favorite_error = None,
            Err(error) => self.favorite_error = Some(error),
        }
    }

    /// Delete a favorite (T6).
    pub fn delete_favorite_row(&mut self, index: usize) {
        let Some(favorite) = self.host_favorites().get(index).cloned() else {
            return;
        };
        let deleted = match self.desktop.delete_favorite(&favorite.id) {
            Ok(()) => Ok(()),
            Err(error) if error == DESKTOP_NOT_IMPLEMENTED => {
                Err("favorites need the live host".into())
            }
            Err(error) => Err(error),
        };
        if let Err(error) = deleted {
            self.favorite_error = Some(error);
        }
    }
}

#[cfg(test)]
mod snippet_delete_confirmation_tests {
    use super::*;

    #[derive(Default)]
    struct Probe {
        calls: Vec<(Owner, Request)>,
        delivery: Option<datazen_ui_api::native_legacy_snippets::Delivery>,
    }

    struct Port(std::rc::Rc<std::cell::RefCell<Probe>>);
    impl DesktopAdapter for Port {
        fn list_connections(&mut self) -> Result<Vec<datazen_ui_api::ConnectionProfile>, String> {
            panic!("snippet-only fixture unexpectedly listed connections")
        }
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&datazen_ui_api::ColumnSort>,
            _: Option<&datazen_ui_api::ColumnFilter>,
        ) -> Result<datazen_ui_api::TablePage, String> {
            panic!("snippet-only fixture unexpectedly read a table")
        }
        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("snippet-only fixture unexpectedly wrote table cells")
        }
        fn supports_native_legacy_snippets(&self) -> bool {
            true
        }
        fn begin_native_legacy_snippets(
            &mut self,
            owner: Owner,
            request: Request,
        ) -> Result<(), Error> {
            self.0.borrow_mut().calls.push((owner, request));
            Ok(())
        }
        fn poll_native_legacy_snippets(
            &mut self,
        ) -> Option<datazen_ui_api::native_legacy_snippets::Delivery> {
            self.0.borrow_mut().delivery.take()
        }
    }

    #[test]
    fn async_editor_snippets_keep_stale_draft_and_drain_away_return_without_apply() {
        use datazen_ui_api::native_legacy_snippets::Delivery;
        let probe = std::rc::Rc::new(std::cell::RefCell::new(Probe::default()));
        let mut state = AppState::default();
        state.desktop = Box::new(Port(probe.clone()));
        state.workspace.save_snippet("same", "original").unwrap();
        let original = state.host_snippets().pop().unwrap();
        state.open_settings(Some("editor"));
        state.open_native_snippet_edit(&original);
        let epoch = state.native_snippet_add.epoch;
        state.native_snippet_add.sql = TextEdit::new("my draft".to_owned());
        state.submit_native_snippet_add(epoch);
        state.submit_native_snippet_add(epoch);
        let owner = {
            let observed = probe.borrow();
            assert_eq!(observed.calls.len(), 1);
            assert_eq!(
                observed.calls[0].1,
                Request::EditSettings {
                    expected: original.clone(),
                    prefix: original.name.clone(),
                    sql: "my draft".into(),
                    description: String::new()
                }
            );
            observed.calls[0].0
        };
        probe.borrow_mut().delivery = Some(Delivery {
            owner,
            result: Err(Error::Stale),
        });
        assert!(state.poll_native_legacy_snippets());
        assert!(state.native_snippet_add.open);
        assert_eq!(state.native_snippet_add.sql.text, "my draft");

        state.refresh_native_snippets(epoch, true);
        let refresh_owner = probe.borrow().calls[1].0;
        let replacement = Snippet {
            sql: "peer changed it".into(),
            ..original.clone()
        };
        probe.borrow_mut().delivery = Some(Delivery {
            owner: refresh_owner,
            result: Ok(Outcome::Refreshed(vec![replacement.clone()])),
        });
        assert!(state.poll_native_legacy_snippets());
        assert_eq!(
            state.native_snippet_add.edit_target.as_ref(),
            Some(&original)
        );
        assert_eq!(state.native_snippet_add.sql.text, "my draft");
        state.submit_native_snippet_add(epoch);
        assert_eq!(
            probe.borrow().calls.len(),
            2,
            "refresh must never rebase or submit a stale draft"
        );
        state.close_native_snippet_add(epoch);
        assert_eq!(
            probe.borrow().calls.len(),
            2,
            "Cancel never enqueues a mutation"
        );

        let list_epoch = state.native_snippet_add.epoch;
        state.refresh_native_snippets(list_epoch, false);
        assert_eq!(
            probe.borrow().calls.len(),
            2,
            "ordinary list has no refresh action"
        );
        state.request_snippet_delete(&original);
        state.answer_snippet_delete(state.native_snippet_delete.confirm.pending_id, true);
        let delete_owner = probe.borrow().calls[2].0;
        probe.borrow_mut().delivery = Some(Delivery {
            owner: delete_owner,
            result: Err(Error::Stale),
        });
        assert!(state.poll_native_legacy_snippets());
        assert!(state.native_snippet_list_recovery());
        state.refresh_native_snippets(list_epoch, false);
        let hidden_owner = probe.borrow().calls[3].0;
        state.set_settings_section("general");
        state.set_settings_section("editor");
        assert_ne!(state.native_snippet_add.epoch, list_epoch);
        probe.borrow_mut().delivery = Some(Delivery {
            owner: hidden_owner,
            result: Ok(Outcome::Refreshed(vec![replacement])),
        });
        assert!(state.poll_native_legacy_snippets());
        assert!(!state.native_snippets_busy());
        assert!(
            state.native_snippet_add.legacy.inventory.is_none(),
            "away-and-return must not publish a previous editor owner's reply"
        );
    }

    #[test]
    fn stale_request_and_changed_live_snippet_cannot_delete() {
        let mut state = AppState::default();
        state.workspace.save_snippet("saved", "SELECT 1;").unwrap();
        let original = state.host_snippets().into_iter().next().unwrap();

        state.request_snippet_delete(&original);
        assert!(
            !state.native_snippet_delete.confirm.is_open(),
            "outside owner"
        );
        state.open_settings(Some("editor"));
        state.request_snippet_delete(&original);
        let first = state.native_snippet_delete.confirm.pending_id;
        state.set_settings_section("general");
        assert!(!state.native_snippet_delete.confirm.is_open());
        state.set_settings_section("editor");
        state.request_snippet_delete(&original);
        let second = state.native_snippet_delete.confirm.pending_id;
        assert_ne!(first, second);
        state.answer_snippet_delete(first, true);
        assert!(state.native_snippet_delete.confirm.is_open());
        assert_eq!(state.host_snippets(), vec![original.clone()]);

        state
            .workspace
            .update_snippet("saved", "SELECT 2;")
            .unwrap();
        state.answer_snippet_delete(second, true);
        assert!(!state.native_snippet_delete.confirm.is_open());
        let current = state.host_snippets();
        assert_eq!(current.len(), 1);
        assert_eq!(current[0].sql, "SELECT 2;");
        assert_ne!(current[0], original);
    }
}
