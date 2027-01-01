//! File save and explicit favorite capture are distinct editor actions.
//! Only a confirmed title is allowed to cross the host's favorites-store port.

use std::rc::Rc;

use datazen_ui_api::KeymapAction;
use rune::{El, KeyEvent, TextEdit, Tx};

use crate::{
    query_editor_tabs::QueryEditorViewport,
    state_def::AppState,
    views::query::query_transaction_modals::{
        build_live_favorite, can_save_favorite, FavoriteNameDialogVm, QueryTransactionHostPort,
        QueryTransactionModalAction,
    },
};

#[derive(Default)]
pub(crate) struct NativeQueryFavorite {
    pending: Option<FavoriteDraft>,
    name: TextEdit,
    epoch: u64,
    save_failed: bool,
}

pub(crate) struct FavoriteDraft {
    owner: QueryEditorViewport,
    connection: String,
    session_generation: u32,
    sql: String,
}

impl FavoriteDraft {
    pub(crate) fn still_current(&self, state: &AppState) -> bool {
        self.owner.owns_current_query(state)
            && state.desktop_connection.as_deref() == Some(self.connection.as_str())
            && state.navigator_value_search_session_generation == Some(self.session_generation)
    }
}

impl AppState {
    pub(crate) fn has_query_favorite_shortcut_context(&self) -> bool {
        self.has_query_shortcut_context()
            && self.desktop_catalog.is_some()
            && self.desktop_connection.is_some()
            && self.navigator_value_search_session_generation.is_some()
    }

    pub(crate) fn native_query_favorite_active(&self) -> bool {
        self.native_query_favorite
            .pending
            .as_ref()
            .is_some_and(|draft| draft.still_current(self))
    }

    pub(super) fn retire_stale_query_favorite(&mut self) -> bool {
        if self.native_query_favorite.pending.is_some() && !self.native_query_favorite_active() {
            self.close_query_favorite();
            return true;
        }
        false
    }

    fn close_query_favorite(&mut self) {
        self.native_query_favorite.pending = None;
        self.native_query_favorite.name = TextEdit::default();
        self.native_query_favorite.save_failed = false;
    }

    fn favorite_draft(&self, sql: &str) -> Option<FavoriteDraft> {
        if sql.is_empty() || self.native_query_favorite.pending.is_some() {
            return None;
        }
        let draft = FavoriteDraft {
            owner: self.query_editor_viewport()?,
            connection: self.desktop_connection.clone()?,
            session_generation: self.navigator_value_search_session_generation?,
            sql: sql.to_owned(),
        };
        draft.still_current(self).then_some(draft)
    }

    pub(crate) fn open_query_favorite(&mut self) {
        // The toolbar star captures the whole draft.
        if let Some(draft) = self.favorite_draft(self.sql.doc().trim()) {
            self.open_captured_query_favorite(draft);
        }
    }

    /// Right-click snapshots its own SQL and connection, before the menu can
    /// receive focus or outlive its original caret/worksheet.
    pub(crate) fn capture_query_context_favorite(&self) -> Option<FavoriteDraft> {
        use crate::components::sql_editor::format_editor_document::context_statement_text;
        use datazen_ui_api::native_sql_format::trim_like_react;

        if !self.has_query_favorite_shortcut_context() || self.sql.composition().is_some() {
            return None;
        }
        let doc = self.sql.doc();
        let main = self.sql.selection().main();
        let sql = if main.from() < main.to() {
            doc.get(main.from()..main.to())?
        } else {
            context_statement_text(doc, main.head)?
        };
        self.favorite_draft(trim_like_react(sql))
    }

    pub(crate) fn open_captured_query_favorite(&mut self, draft: FavoriteDraft) {
        if self.native_query_favorite.pending.is_none() && draft.still_current(self) {
            self.native_query_favorite.name = TextEdit::default();
            self.native_query_favorite.name.focused = true;
            self.native_query_favorite.epoch = self.native_query_favorite.epoch.wrapping_add(1);
            self.native_query_favorite.save_failed = false;
            self.native_query_favorite.pending = Some(draft);
        }
    }

    fn handle_query_favorite_action(
        &mut self,
        epoch: u64,
        action: QueryTransactionModalAction,
        tx: &mut Tx,
    ) {
        use QueryTransactionModalAction::{FavoriteCancel, FavoriteSave};

        // Don't let a late callback from a removed/previous modal write,
        // close a newer dialog, or capture SQL from the newly selected tab.
        if self.native_query_favorite.epoch != epoch || !self.native_query_favorite_active() {
            return;
        }
        let closed = match action {
            FavoriteCancel => true,
            FavoriteSave if can_save_favorite(&self.native_query_favorite.name.text) => {
                let Some(draft) = self.native_query_favorite.pending.as_ref() else {
                    return;
                };
                let result = self.desktop.save_favorite(
                    &draft.connection,
                    self.native_query_favorite.name.text.trim(),
                    &draft.sql,
                );
                if result.is_ok() {
                    // A favorite may only contain a selection. It never changes
                    // the file's saved revision or clears the editor's dirty mark.
                    crate::views::workspace::query_favorite_ui::refresh(self);
                    true
                } else {
                    // The host error may contain a local path. Keep the form
                    // retryable and show a localized, non-sensitive error.
                    self.native_query_favorite.save_failed = true;
                    false
                }
            }
            _ => false,
        };
        if !closed {
            return;
        }

        // Both production openers capture an exact Query draft, and dispatch
        // above checked its epoch, attachment, and selected viewport. Do not
        // steal an unrelated focus that already left the live modal.
        let restore = !self.results.focused
            && tx
                .focused()
                .is_none_or(|key| key == "input" || key.starts_with("query-favorite-"));
        self.close_query_favorite();
        if restore {
            self.sql.focus();
            tx.focus("sql-editor-scroll", tx.by_keys() || tx.focus_visible());
        }
    }
}

pub(super) fn shortcut(state: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if !state.native_editor_shortcut_matches(KeymapAction::SaveQuery, ev, tx)
        || !state.has_query_shortcut_context()
        || !state.owns_query_document_shortcut(tx)
    {
        return false;
    }
    // Consume the shortcut even on an empty document and ignore key repeat.
    if !tx.key_repeat() {
        state.save_query_file(tx);
    }
    true
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let form = &state.native_query_favorite;
    let Some(draft) = form
        .pending
        .as_ref()
        .filter(|draft| draft.still_current(state))
    else {
        return;
    };
    let epoch = form.epoch;
    let favorite = FavoriteNameDialogVm {
        open: true,
        favorite_name: form.name.clone(),
        favorite_dialog_sql: draft.sql.clone(),
    };
    let host = QueryTransactionHostPort {
        on_action: None,
        favorite_name_edit: Some(Rc::new(|s: &mut AppState| {
            &mut s.native_query_favorite.name
        })),
    };
    build_live_favorite(
        &favorite,
        &host,
        epoch,
        form.save_failed,
        dark,
        layer,
        Some(Rc::new(move |s: &mut AppState, action, tx| {
            s.handle_query_favorite_action(epoch, action, tx)
        })),
    );
}
