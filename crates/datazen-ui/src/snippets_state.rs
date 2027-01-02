use crate::state_def::AppState;
use datazen_ui_api::{WorkspaceApi, DESKTOP_NOT_IMPLEMENTED};
use rune::{El, TextEdit};
use std::sync::Arc;

use crate::hooks::confirm_dialog::{ConfirmDialogHost, ConfirmDialogState, ConfirmOptionsVm};
use crate::{i18n::t, ui::confirm_dialog::ConfirmKind};
use datazen_ui_api::native_legacy_snippets::{Error, Outcome, Owner, Request};
use datazen_ui_api::Snippet;

#[derive(Default)]
pub(crate) struct NativeSnippetDelete {
    confirm: ConfirmDialogState,
    target: Option<datazen_ui_api::Snippet>,
}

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
    inventory: Option<Arc<Vec<Snippet>>>,
    list_recovery: bool,
    remote_login_retired: bool,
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
    let pending = &state.query.native_snippet_delete;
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
        if self.desktop.remote_snippets_login_current().is_some() {
            return self.host_snippets_snapshot().as_ref().clone();
        }
        self.desktop
            .snippets()
            .unwrap_or_else(|_| self.workspace.snippets())
    }

    pub(crate) fn host_snippets_snapshot(&self) -> Arc<Vec<Snippet>> {
        if let Some(current) = self.desktop.remote_snippets_login_current() {
            return if current {
                self.query.native_snippet_add
                    .legacy
                    .inventory
                    .clone()
                    .unwrap_or_default()
            } else {
                Arc::default()
            };
        }
        self.desktop
            .snippets_snapshot()
            .unwrap_or_else(|_| Arc::new(self.workspace.snippets()))
    }

    pub(crate) fn native_editor_snippets(&self) -> Arc<Vec<Snippet>> {
        if self.desktop.remote_snippets_login_current().is_some() {
            return self.host_snippets_snapshot();
        }
        self.query.native_snippet_add
            .legacy
            .inventory
            .clone()
            .unwrap_or_else(|| self.host_snippets_snapshot())
    }

    pub(crate) fn native_snippet_inventory_ready(&self) -> bool {
        match self.desktop.remote_snippets_login_current() {
            None => true,
            Some(current) => current && self.query.native_snippet_add.legacy.inventory.is_some(),
        }
    }

    pub(crate) fn remote_snippet_row_current(&self, target: &Snippet) -> bool {
        self.desktop.remote_snippets_login_current().is_none()
            || (self.native_snippet_inventory_ready()
                && target.metadata.is_some()
                && self.host_snippets_snapshot().contains(target))
    }

    pub(crate) fn refresh_remote_snippets(&mut self) {
        if self.desktop.remote_snippets_login_current() == Some(true)
            && !self.query.native_snippet_add.open
            && !self.query.native_snippet_delete.confirm.is_open()
            && !self.native_snippets_busy()
        {
            self.begin_legacy_snippets(LegacyIntent::RefreshList, Request::Refresh);
        }
    }

    pub(crate) fn supports_async_snippets(&self) -> bool {
        self.desktop.supports_native_legacy_snippets()
    }

    pub(crate) fn native_snippets_busy(&self) -> bool {
        self.query.native_snippet_add.legacy.pending.is_some()
    }

    pub(crate) fn native_snippet_write_pending(&self) -> bool {
        self.query.native_snippet_add
            .legacy
            .pending
            .is_some_and(|pending| {
                pending.owner.ui_epoch == self.query.native_snippet_add.epoch
                    && pending.intent == LegacyIntent::SaveDraft
            })
    }

    pub(crate) fn native_snippet_list_recovery(&self) -> bool {
        match self.desktop.remote_snippets_login_current() {
            Some(current) => current,
            None => self.supports_async_snippets() && self.query.native_snippet_add.legacy.list_recovery,
        }
    }

    pub(crate) fn refresh_native_snippets(&mut self, epoch: u64, draft: bool) {
        if !self.on_editor_settings()
            || self.query.native_snippet_add.epoch != epoch
            || self.query.native_snippet_add.open != draft
            || self.query.native_snippet_delete.confirm.is_open()
            || self.native_snippets_busy()
            || !(if draft {
                self.supports_async_snippets() && self.query.native_snippet_add.may_refresh_after_error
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
            .query.native_snippet_add
            .legacy
            .serial
            .checked_add(1)
            .filter(|_| self.query.native_snippet_add.epoch != u64::MAX)
        else {
            self.show_legacy_snippet_error(intent, Error::Unavailable);
            return;
        };
        let owner = Owner {
            ui_epoch: self.query.native_snippet_add.epoch,
            operation_serial: serial,
        };
        self.query.native_snippet_add.legacy.serial = serial;
        match self.desktop.begin_native_legacy_snippets(owner, request) {
            Ok(()) => {
                self.query.native_snippet_add.legacy.pending = Some(LegacyPending { owner, intent });
                if self.desktop.remote_snippets_login_current().is_some() {
                    self.query.native_snippet_add.legacy.inventory = None;
                }
            }
            Err(error) => self.show_legacy_snippet_error(intent, error),
        }
    }

    fn show_legacy_snippet_error(&mut self, intent: LegacyIntent, error: Error) {
        let key = match error {
            Error::Busy => "settings.nativeSnippet.busy",
            Error::Stale => "settings.nativeSnippet.refreshRequired",
            Error::Invalid if self.desktop.remote_snippets_login_current().is_some() => {
                "settings.nativeSnippet.remoteInvalid"
            }
            Error::Invalid => "settings.nativeSnippet.invalid",
            Error::TooLarge => "settings.nativeSnippet.tooLarge",
            Error::Unsupported | Error::Unavailable
                if self.desktop.remote_snippets_login_current().is_some() =>
            {
                "settings.nativeSnippet.remoteUnavailable"
            }
            Error::Unsupported | Error::Unavailable => "settings.nativeSnippet.unavailable",
        };
        let text = crate::i18n::with_language(self.builtin_language(), || t(key)).to_owned();
        let recoverable = self.desktop.remote_snippets_login_current() == Some(true)
            || matches!(error, Error::Busy | Error::Stale | Error::Unavailable);
        if matches!(intent, LegacyIntent::SaveDraft | LegacyIntent::RefreshDraft) {
            self.query.native_snippet_add.may_refresh_after_error = recoverable
                && (self.query.native_snippet_add.edit_target.is_some()
                    || self.desktop.remote_snippets_login_current().is_some());
            self.query.native_snippet_add.error = Some(text);
        } else {
            self.query.native_snippet_add.legacy.list_recovery = recoverable;
            self.query.snippet_error = Some(text);
        }
    }

    pub(crate) fn poll_native_legacy_snippets(&mut self) -> bool {
        let remote = self.desktop.remote_snippets_login_current();
        if remote == Some(false) {
            let _ = self.desktop.poll_native_legacy_snippets();
            if self.query.native_snippet_add.legacy.remote_login_retired {
                return false;
            }
            self.query.native_snippet_add.legacy.pending = None;
            self.query.native_snippet_add.legacy.inventory = None;
            self.retire_native_snippet_add();
            self.retire_snippet_delete_confirmation();
            self.query.native_snippet_add.legacy.remote_login_retired = true;
            self.show_legacy_snippet_error(LegacyIntent::RefreshList, Error::Unavailable);
            return true;
        }
        let Some(delivery) = self.desktop.poll_native_legacy_snippets() else {
            return false;
        };
        let Some(pending) = self.query.native_snippet_add.legacy.pending else {
            return false;
        };
        if pending.owner != delivery.owner {
            return false;
        }
        self.query.native_snippet_add.legacy.pending = None;
        let is_draft = matches!(
            pending.intent,
            LegacyIntent::RefreshDraft | LegacyIntent::SaveDraft
        );
        let owner_current = self.on_editor_settings()
            && pending.owner.ui_epoch == self.query.native_snippet_add.epoch
            && is_draft == self.query.native_snippet_add.open;
        if !owner_current && remote.is_none() {
            return true;
        }
        let intent = if owner_current {
            pending.intent
        } else {
            LegacyIntent::RefreshList
        };
        let inventory = match (pending.intent, delivery.result) {
            (
                LegacyIntent::RefreshList | LegacyIntent::RefreshDraft,
                Ok(Outcome::Refreshed(rows)),
            )
            | (LegacyIntent::SaveDraft, Ok(Outcome::Applied(rows) | Outcome::Unchanged(rows)))
            | (LegacyIntent::Delete, Ok(Outcome::Applied(rows))) => rows,
            (_, Err(error)) => {
                self.show_legacy_snippet_error(intent, error);
                return true;
            }
            _ => {
                self.show_legacy_snippet_error(intent, Error::Unavailable);
                return true;
            }
        };
        if intent == LegacyIntent::SaveDraft {
            self.retire_native_snippet_add();
        }
        self.query.native_snippet_add.legacy.inventory = Some(Arc::new(inventory));
        if intent == LegacyIntent::RefreshDraft {
            let stale = self
                .query.native_snippet_add
                .edit_target
                .as_ref()
                .is_some_and(|expected| !self.is_current_snippet_edit(expected));
            if stale {
                self.show_legacy_snippet_error(intent, Error::Stale);
            } else {
                self.query.native_snippet_add.may_refresh_after_error = false;
                self.query.native_snippet_add.error = None;
            }
        } else {
            self.query.native_snippet_add.legacy.list_recovery = false;
            self.query.snippet_error = None;
        }
        true
    }

    pub(crate) fn open_native_snippet_add(&mut self) {
        self.begin_native_snippet_draft(None);
    }

    pub(crate) fn open_native_snippet_edit(&mut self, target: &datazen_ui_api::Snippet) {
        if !self.on_editor_settings()
            || self.query.native_snippet_add.open
            || self.query.native_snippet_delete.confirm.is_open()
            || self.native_snippets_busy()
        {
            return;
        }
        if self.is_current_snippet_edit(target) {
            self.begin_native_snippet_draft(Some(target.clone()));
        } else {
            self.query.snippet_error = Some(self.snippet_edit_stale_message());
        }
    }

    fn is_current_snippet_edit(&self, target: &datazen_ui_api::Snippet) -> bool {
        if self.desktop.remote_snippets_login_current().is_some() {
            return self.remote_snippet_row_current(target);
        }
        let inventory = self.native_editor_snippets();
        let mut matches = inventory.iter().filter(|row| row.name == target.name);
        matches.next() == Some(target) && matches.next().is_none()
    }

    fn is_current_snippet_delete(&self, target: &Snippet) -> bool {
        if self.supports_async_snippets() {
            self.is_current_snippet_edit(target)
        } else {
            self.host_snippets_snapshot().contains(target)
        }
    }

    fn snippet_edit_stale_message(&self) -> String {
        crate::i18n::with_language(self.builtin_language(), || {
            t("settings.nativeSnippet.editStale")
        })
        .to_owned()
    }

    fn begin_native_snippet_draft(&mut self, target: Option<datazen_ui_api::Snippet>) {
        if !self.native_snippet_inventory_ready()
            || !self.on_editor_settings()
            || self.query.native_snippet_add.open
            || self.query.native_snippet_delete.confirm.is_open()
            || self.native_snippets_busy()
        {
            return;
        }
        let Some(epoch) = self.query.native_snippet_add.epoch.checked_add(1) else {
            return;
        };
        let mut draft = NativeSnippetAdd {
            open: true,
            epoch,
            legacy: std::mem::take(&mut self.query.native_snippet_add.legacy),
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
        self.query.snippet_error = None;
        self.query.native_snippet_add = draft;
    }

    pub(crate) fn close_native_snippet_add(&mut self, epoch: u64) {
        if self.query.native_snippet_add.epoch == epoch && !self.native_snippet_write_pending() {
            self.retire_native_snippet_add();
        }
    }

    pub(crate) fn retire_native_snippet_add(&mut self) {
        let mut legacy = std::mem::take(&mut self.query.native_snippet_add.legacy);
        if self.desktop.remote_snippets_login_current().is_none() {
            legacy.inventory = None;
            if legacy.list_recovery {
                self.query.snippet_error = None;
            }
            legacy.list_recovery = false;
        }
        self.query.native_snippet_add = NativeSnippetAdd {
            epoch: self.query.native_snippet_add.epoch.saturating_add(1),
            legacy,
            ..Default::default()
        };
    }

    pub(crate) fn submit_native_snippet_add(&mut self, epoch: u64) {
        let draft = &self.query.native_snippet_add;
        if !self.on_editor_settings()
            || !draft.open
            || draft.epoch != epoch
            || self.native_snippets_busy()
        {
            return;
        }
        if !self.native_snippet_inventory_ready() {
            self.show_legacy_snippet_error(LegacyIntent::SaveDraft, Error::Stale);
            return;
        }
        let remote = self.desktop.remote_snippets_login_current().is_some();
        let target = draft.edit_target.clone();
        let field = |text: &str, observed: Option<&str>| {
            if remote && observed == Some(text) {
                text.to_owned()
            } else {
                text.trim().to_owned()
            }
        };
        let name = field(
            &draft.name.text,
            target.as_ref().map(|row| row.name.as_str()),
        );
        let sql = field(&draft.sql.text, target.as_ref().map(|row| row.sql.as_str()));
        let description = field(
            &draft.description.text,
            target
                .as_ref()
                .and_then(|row| row.metadata.as_ref())
                .map(|meta| meta.description.as_str()),
        );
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
            self.query.native_snippet_add.may_refresh_after_error = false;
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
                self.query.native_snippet_add.error = Some(
                    crate::i18n::with_language(self.builtin_language(), || t(error_key)).to_owned(),
                );
                return;
            }
            let request = if let Some(expected) = target {
                if !self.is_current_snippet_edit(&expected) {
                    self.show_legacy_snippet_error(LegacyIntent::SaveDraft, Error::Stale);
                    return;
                }
                if unchanged && !remote {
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
            self.query.native_snippet_add.error = None;
            self.begin_legacy_snippets(LegacyIntent::SaveDraft, request);
            return;
        }
        let result = if sql.is_empty() {
            Err(crate::i18n::with_language(self.builtin_language(), || {
                t("query.snippets.templateRequired")
            })
            .to_owned())
        } else if let Some(target) = target {
            if !self.is_current_snippet_edit(&target) {
                Err(self.snippet_edit_stale_message())
            } else if unchanged {
                Ok(())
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
                self.query.snippet_error = None;
                self.retire_native_snippet_add();
            }
            Err(error) => self.query.native_snippet_add.error = Some(error),
        }
    }

    pub(crate) fn on_editor_settings(&self) -> bool {
        self.library_snippets() || self.in_settings_section("editor")
    }

    pub(crate) fn request_snippet_delete(&mut self, target: &datazen_ui_api::Snippet) {
        if !self.on_editor_settings()
            || self.query.native_snippet_add.open
            || self.query.native_snippet_delete.confirm.is_open()
            || self.native_snippets_busy()
            || !self.is_current_snippet_delete(target)
        {
            return;
        }
        let options = crate::i18n::with_language(self.builtin_language(), || ConfirmOptionsVm {
            title: t("query.snippets.deleteConfirmTitle").to_owned(),
            message: t("query.snippets.deleteConfirmMessage").replace("{prefix}", &target.name),
            kind: ConfirmKind::Warning,
            ..ConfirmOptionsVm::default()
        });
        self.query.native_snippet_delete.target = Some(target.clone());
        self.query.native_snippet_delete.confirm.open(options);
    }

    fn answer_snippet_delete(&mut self, id: u64, result: bool) {
        if !self.on_editor_settings() {
            return;
        }
        let Some(ok) = self.query.native_snippet_delete.confirm.answer(id, result) else {
            return;
        };
        let target = self.query.native_snippet_delete.target.take();
        if let Some(expected) = target.filter(|_| ok) {
            if self.supports_async_snippets() {
                if self.is_current_snippet_delete(&expected) {
                    self.query.snippet_error = None;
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
        let _ = self.query.native_snippet_delete.confirm.answer_pending(false);
        self.query.native_snippet_delete.target = None;
    }

    pub fn delete_snippet(&mut self, name: &str) {
        if self.supports_async_snippets() {
            return;
        }
        let deleted = match self.desktop.delete_snippet(name) {
            Ok(()) => Ok(()),
            Err(error) if error == DESKTOP_NOT_IMPLEMENTED => self.workspace.delete_snippet(name),
            Err(error) => Err(error),
        };
        if let Err(error) = deleted {
            self.query.snippet_error = Some(error);
        }
    }

    pub fn host_favorites(&self) -> Vec<datazen_ui_api::FavoriteSpec> {
        self.desktop.favorites().unwrap_or_default()
    }
}

#[cfg(test)]
mod snippet_delete_confirmation_tests;
