//! The genuine Query canvas uses the same SQL actions as its toolbar and shortcuts.
//! Right-click preserves the selected text; late callbacks may not retarget another draft.
use crate::{
    i18n::t,
    query_editor_tabs::QueryEditorViewport,
    sql_editor::{reveal_query_byte, QUERY_EDITOR},
    ui::{
        kit::kit,
        menu::{self, Item},
    },
    AppState,
};
use rune::{El, Key, KeyEvent, Mods, Tx};

#[derive(Clone, Copy, PartialEq, Eq)]
enum SqlAction {
    Run,
    RunSelection,
    Format,
    Comment,
    AddFavorite,
}

impl SqlAction {
    const ORDER: [Self; 5] = [
        Self::Run,
        Self::RunSelection,
        Self::Format,
        Self::Comment,
        Self::AddFavorite,
    ];

    fn spec(self, has_sql: bool, selection: bool, modifier: &str) -> (bool, Option<String>) {
        match self {
            Self::Run => (has_sql, Some(format!("{modifier}+Enter"))),
            Self::RunSelection => (selection, Some(format!("{modifier}+Enter"))),
            Self::Format => (has_sql, None),
            Self::Comment => (has_sql || selection, Some(format!("{modifier}+/"))),
            Self::AddFavorite => (has_sql, Some(format!("{modifier}+S"))),
        }
    }
}

#[derive(Clone, Copy)]
enum Command {
    Edit(char),
    Sql(SqlAction),
}

fn current(state: &AppState, owner: &QueryEditorViewport, epoch: u64) -> bool {
    owner.owns_current_query(state)
        && state.query_editor_tabs.context_epoch == epoch
        && state.query_editor_tabs.context_point.is_some()
        && state.sql.composition().is_none()
}

fn activate(
    state: &mut AppState,
    tx: &mut Tx,
    owner: &QueryEditorViewport,
    epoch: u64,
    cmd: Command,
) {
    if !current(state, owner, epoch) {
        return;
    }
    let favorite = state.query_editor_tabs.context_favorite.take();
    state.close_query_document_context();
    state.results.focused = false;
    state.sql.focus();
    tx.focus(QUERY_EDITOR, false);
    match cmd {
        Command::Edit('v') => {
            let owner = owner.clone();
            let revision = state.sql.revision();
            let selection = state.sql.selection().clone();
            tx.read_clipboard(move |s: &mut AppState, content, tx| {
                if owner.owns_current_query(s)
                    && s.owns_query_document_shortcut(tx)
                    && s.sql.revision() == revision
                    && s.sql.selection() == &selection
                    && !content.text().is_empty()
                {
                    s.sql.insert(content.text());
                    reveal_query_byte(s, tx, s.sql.main_head(), false);
                }
            });
        }
        Command::Edit(c) => {
            crate::sql_editor::on_query_key(
                &mut state.sql,
                &KeyEvent {
                    key: Key::Command(c),
                    mods: Mods::default(),
                },
                tx,
            );
        }
        Command::Sql(SqlAction::RunSelection) if state.sql.selected_text().trim().is_empty() => {}
        // Use the same strategy/owner gate as the toolbar and editor shortcut.
        // A nonblank selection takes precedence there; ordinary Run may need Ask.
        Command::Sql(SqlAction::Run | SqlAction::RunSelection) => {
            state.request_query_run_ask(tx, crate::query_editor_tabs::execution_ask::Opener::Editor)
        }
        Command::Sql(SqlAction::Format) => state.format_query_from_context_menu(tx),
        Command::Sql(SqlAction::Comment) => {
            state.sql.toggle_query_line_comments();
        }
        Command::Sql(SqlAction::AddFavorite) => {
            if let Some(draft) = favorite {
                state.open_captured_query_favorite(draft);
            }
        }
    }
}

pub(super) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(owner) = state
        .query_editor_viewport()
        .filter(|o| o.owns_current_query(state))
    else {
        return;
    };
    let epoch = state.query_editor_tabs.context_epoch;
    let Some(point) = state.query_editor_tabs.context_point else {
        return;
    };
    // Point-anchored overlay only: the existing scroll canvas keeps its layout and focus key.
    let mut menu = menu::context_menu("query-document-context", rune::el(), Some(point));
    let item = |label, cmd, disabled| {
        let owner = owner.clone();
        Item::<AppState>::new(t(label))
            .disabled(disabled)
            .on_select_tx(move |s, tx| activate(s, tx, &owner, epoch, cmd))
    };
    let has_selection = !state.sql.selected_text().is_empty();
    let has_sql = !state.sql.doc().trim().is_empty();
    // These are the four actual editor actions, in the existing order.
    for (label, c, disabled) in [
        ("menu.cut", 'x', !has_selection),
        ("menu.copy", 'c', !has_selection),
        ("menu.paste", 'v', false),
        ("common.selectAll", 'a', false),
    ] {
        menu = menu.item(item(label, Command::Edit(c), disabled));
    }
    menu = menu.separator();
    let modifier = if cfg!(target_os = "macos") {
        "⌘"
    } else {
        "Ctrl"
    };
    for cmd in SqlAction::ORDER {
        let label = match cmd {
            SqlAction::Run => "query.run",
            SqlAction::RunSelection => "query.runSelection",
            SqlAction::Format => "query.format",
            SqlAction::Comment => "query.comment",
            SqlAction::AddFavorite if state.has_query_favorite_shortcut_context() => {
                menu = menu.separator();
                "common.addToFavorites"
            }
            SqlAction::AddFavorite => continue,
        };
        let (enabled, mut shortcut) = cmd.spec(has_sql, has_selection, modifier);
        if matches!(cmd, SqlAction::Run | SqlAction::RunSelection)
            && state.uses_alternate_execute_shortcut()
        {
            shortcut = Some(format!("{modifier}+R"));
        }
        let busy = state.query_loading.is_some() || state.native_query_selected();
        let unavailable = match cmd {
            SqlAction::Run | SqlAction::RunSelection => busy,
            SqlAction::Format => busy || state.desktop.native_sql_format_context().is_none(),
            SqlAction::AddFavorite => !state
                .query_editor_tabs
                .context_favorite
                .as_ref()
                .is_some_and(|draft| draft.still_current(state)),
            _ => false,
        };
        let mut row = item(label, Command::Sql(cmd), !enabled || unavailable);
        if let Some(shortcut) = shortcut {
            row = row.shortcut(shortcut);
        }
        menu = menu.item(row);
    }
    let _ = menu
        .on_close(move |s: &mut AppState| {
            if current(s, &owner, epoch) {
                s.close_query_document_context();
            }
        })
        .close_on_select(false)
        .build(kit(dark), layer);
}
