use std::{rc::Rc, sync::Arc};

use rune::{El, Tx};

use crate::{
    components::sql_editor::snippets::builtin_sql_snippets,
    sql_editor::builtin_snippets,
    views::query::toolbar::snippet_menu_button::{self, SnippetChoice},
    AppState,
};

pub(super) const TRIGGER: &str = snippet_menu_button::TRIGGER_KEY;
const FIRST: &str = "snippet-select-all";

fn toggle(state: &mut AppState, tx: &mut Tx) {
    if state.query_snippet_menu_owner().is_some() {
        dismiss(state, tx);
        return;
    }
    let Some(owner) = state.snippet_edit_owner() else {
        return;
    };
    state.refresh_remote_snippets();
    state.set_query_snippet_menu_owner(Some(owner));
    state.query.active_editor.sql.focused = false;
    state.query.active_editor.sql.completion_close();
    state.query.active_editor.results.focused = false;
    tx.instant();
    tx.focus(FIRST, tx.by_keys());
}

fn dismiss(state: &mut AppState, tx: &mut Tx) {
    state.set_query_snippet_menu_owner(None);
    tx.instant();
    tx.return_focus(TRIGGER, tx.by_keys());
}

pub(super) fn trigger(state: &AppState, dark: bool) -> El {
    snippet_menu_button::trigger(
        state.query_snippet_menu_owner().is_some(),
        state.snippet_edit_owner().is_none(),
        Rc::new(toggle),
        dark,
    )
}

fn saved_still_current(
    item: &datazen_ui_api::Snippet,
    current: impl FnOnce() -> Arc<Vec<datazen_ui_api::Snippet>>,
) -> bool {
    !item.sql.is_empty()
        && current()
            .iter()
            .any(|row| row.name == item.name && row.sql == item.sql)
}

pub(super) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(owner) = state.query_snippet_menu_owner() else {
        return;
    };
    let saved = state.host_snippets_snapshot();
    let authorized = Arc::clone(&saved);
    layer.push(snippet_menu_button::popup_with_status(
        &saved,
        Rc::new(move |state: &mut AppState, tx, choice| {
            if state.query_snippet_menu_owner() != Some(owner) {
                return;
            }
            match choice {
                SnippetChoice::Saved(index) => {
                    let Some(item) = authorized.get(index) else {
                        return;
                    };
                    if !state.remote_snippet_row_current(item)
                        || !saved_still_current(item, || state.host_snippets_snapshot())
                    {
                        return;
                    }
                    state.insert_snippet_sql(&item.sql);
                }
                SnippetChoice::Builtin(index) => {
                    let Some(item) = builtin_sql_snippets().get(index) else {
                        return;
                    };
                    if !builtin_snippets::insert(&mut state.query.active_editor.sql, &item.template) {
                        return;
                    }
                }
            }

            state.set_query_snippet_menu_owner(None);
            state.query.active_editor.sql.focus();
            state.query.active_editor.results.focused = false;
            tx.instant();
            tx.focus(crate::sql_editor::QUERY_EDITOR, false);
        }),
        Rc::new(dismiss),
        dark,
        (!state.native_snippet_inventory_ready()).then(|| {
            crate::i18n::t(if state.native_snippets_busy() {
                "common.loading"
            } else {
                "settings.nativeSnippet.remoteUnavailable"
            })
        }),
    ));
}

#[cfg(test)]
mod tests {
    use super::saved_still_current;
    use datazen_ui_api::{Snippet, SnippetMetadata};
    use std::sync::Arc;

    #[test]
    fn saved_menu_action_needs_the_same_original_name_and_sql_not_the_old_index() {
        let original = Snippet {
            name: "mine".into(),
            sql: "SELECT '${1:literal} 中文'".into(),
            metadata: None,
        };
        let other = Snippet {
            name: "other".into(),
            ..original.clone()
        };
        let changed = Snippet {
            sql: "SELECT 2".into(),
            ..original.clone()
        };
        let metadata_only = Snippet {
            metadata: Some(SnippetMetadata {
                id: "id".into(),
                description: "desc".into(),
            }),
            ..original.clone()
        };
        assert!(saved_still_current(&original, || Arc::new(vec![
            other.clone(),
            metadata_only
        ])));
        assert!(!saved_still_current(&original, || Arc::new(vec![
            other, changed
        ])));
        assert!(!saved_still_current(&original, || Arc::new(Vec::new())));
        let empty = Snippet {
            sql: String::new(),
            ..original
        };
        assert!(!saved_still_current(&empty, || panic!(
            "empty SQL never reopens the current store"
        )));
    }
}
