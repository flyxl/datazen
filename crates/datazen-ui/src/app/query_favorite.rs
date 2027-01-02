
use std::rc::Rc;

use datazen_ui_api::KeymapAction;
use rune::{El, KeyEvent, TextEdit, Tx};

use crate::{
    query_editor_tabs::QueryEditorViewport,
    state_def::AppState,
    views::query::query_transaction_modals::{
        build_favorite, can_save_favorite, QueryTransactionModalAction,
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
            && state.connection.desktop_connection.as_deref() == Some(self.connection.as_str())
            && state.connection.navigator_value_search_session_generation == Some(self.session_generation)
    }
}

impl AppState {
    pub(crate) fn has_query_favorite_shortcut_context(&self) -> bool {
        self.has_query_shortcut_context()
            && self.connection.desktop_catalog.is_some()
            && self.connection.desktop_connection.is_some()
            && self.connection.navigator_value_search_session_generation.is_some()
    }

    pub(crate) fn native_query_favorite_active(&self) -> bool {
        self.query.native_query_favorite
            .pending
            .as_ref()
            .is_some_and(|draft| draft.still_current(self))
    }

    pub(super) fn retire_stale_query_favorite(&mut self) -> bool {
        if self.query.native_query_favorite.pending.is_some() && !self.native_query_favorite_active() {
            self.close_query_favorite();
            return true;
        }
        false
    }

    fn close_query_favorite(&mut self) {
        self.query.native_query_favorite.pending = None;
        self.query.native_query_favorite.name = TextEdit::default();
        self.query.native_query_favorite.save_failed = false;
    }

    fn favorite_draft(&self, sql: &str) -> Option<FavoriteDraft> {
        if sql.is_empty() || self.query.native_query_favorite.pending.is_some() {
            return None;
        }
        let draft = FavoriteDraft {
            owner: self.query_editor_viewport()?,
            connection: self.connection.desktop_connection.clone()?,
            session_generation: self.connection.navigator_value_search_session_generation?,
            sql: sql.to_owned(),
        };
        draft.still_current(self).then_some(draft)
    }

    pub(crate) fn open_query_favorite(&mut self) {
        if let Some(draft) = self.favorite_draft(self.query.active_editor.sql.doc().trim()) {
            self.open_captured_query_favorite(draft);
        }
    }

    pub(crate) fn capture_query_context_favorite(&self) -> Option<FavoriteDraft> {
        use crate::components::sql_editor::format_editor_document::context_statement_text;
        use datazen_ui_api::native_sql_format::trim_like_react;

        if !self.has_query_favorite_shortcut_context() || self.query.active_editor.sql.composition().is_some() {
            return None;
        }
        let doc = self.query.active_editor.sql.doc();
        let main = self.query.active_editor.sql.selection().main();
        let sql = if main.from() < main.to() {
            doc.get(main.from()..main.to())?
        } else {
            context_statement_text(doc, main.head)?
        };
        self.favorite_draft(trim_like_react(sql))
    }

    pub(crate) fn open_captured_query_favorite(&mut self, draft: FavoriteDraft) {
        if self.query.native_query_favorite.pending.is_none() && draft.still_current(self) {
            self.query.native_query_favorite.name = TextEdit::default();
            self.query.native_query_favorite.name.focused = true;
            self.query.native_query_favorite.epoch = self.query.native_query_favorite.epoch.wrapping_add(1);
            self.query.native_query_favorite.save_failed = false;
            self.query.native_query_favorite.pending = Some(draft);
        }
    }

    fn handle_query_favorite_action(
        &mut self,
        epoch: u64,
        action: QueryTransactionModalAction,
        tx: &mut Tx,
    ) {
        use QueryTransactionModalAction::{FavoriteCancel, FavoriteSave};

        if self.query.native_query_favorite.epoch != epoch || !self.native_query_favorite_active() {
            return;
        }
        let closed = match action {
            FavoriteCancel => true,
            FavoriteSave if can_save_favorite(&self.query.native_query_favorite.name.text) => {
                let Some(draft) = self.query.native_query_favorite.pending.as_ref() else {
                    return;
                };
                let result = self.desktop.save_favorite(
                    &draft.connection,
                    self.query.native_query_favorite.name.text.trim(),
                    &draft.sql,
                );
                if result.is_ok() {
                    crate::views::workspace::query_favorite_ui::refresh(self);
                    true
                } else {
                    self.query.native_query_favorite.save_failed = true;
                    false
                }
            }
            _ => false,
        };
        if !closed {
            return;
        }

        let restore = !self.query.active_editor.results.focused
            && tx
                .focused()
                .is_none_or(|key| key == "input" || key.starts_with("query-favorite-"));
        self.close_query_favorite();
        if restore {
            self.query.active_editor.sql.focus();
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
    if !tx.key_repeat() {
        state.save_query_file(tx);
    }
    true
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let form = &state.query.native_query_favorite;
    let Some(draft) = form
        .pending
        .as_ref()
        .filter(|draft| draft.still_current(state))
    else {
        return;
    };
    let epoch = form.epoch;
    build_favorite(
        &form.name,
        &draft.sql,
        Rc::new(|s: &mut AppState| &mut s.query.native_query_favorite.name),
        epoch,
        form.save_failed,
        dark,
        layer,
        Rc::new(move |s: &mut AppState, action, tx| {
            s.handle_query_favorite_action(epoch, action, tx);
        }),
    );
}
