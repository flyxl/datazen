//! Render the native host's connection-scoped history without doing IO during a frame.
use crate::query_history_state::HistoryMenu;
use crate::state_def::AppState;
use crate::support::formatters::{format_last_connected, parse_zoned_instant};
use crate::ui::prelude::*;
use crate::views::query::query_sidebar_section::{
    history::{history_entry_content, legacy_sections, scope_row, search_row, searched_sections},
    HistoryScope,
};
use datazen_ui_api::{
    ToolbarQueryHistoryEffectiveScope, ToolbarQueryHistoryEntry, ToolbarQueryHistorySearchError,
};
use rune::tok;

fn toolbar_metadata(entry: &ToolbarQueryHistoryEntry) -> Vec<String> {
    let mut parts = vec![format!("{}ms", entry.execution_time_ms)];
    if let Some(rows) = entry.rows_affected {
        parts.push(t("query.historyRows").replace("{count}", &rows.to_string()));
    }
    let time = &entry.record.executed_at;
    // The adapter emits RFC3339. Never let the legacy formatter's raw-string
    // fallback echo an unexpected path, message or unbounded text.
    if time.len() <= 40
        && time
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'-' | b'+' | b':' | b'.' | b'T' | b'Z'))
        && parse_zoned_instant(time)
            .and_then(chrono::DateTime::from_timestamp_millis)
            .is_some()
    {
        parts.push(format_last_connected(Some(time)));
    }
    parts
}

pub(super) fn panel(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    panel_with_search_mode(state, theme, dark, state.uses_toolbar_history_search())
}

/// Only a completed authoritative reply can establish the absence of
/// history on this connection (not a no-match search or pending/error).
pub(super) fn confirmed_empty(state: &AppState, host_search: bool) -> bool {
    if host_search {
        matches!(state.current_toolbar_history_search(), Some(Ok(page)) if page.connection_total == 0)
    } else {
        !state.query_history.pending
            && matches!(&state.query_history.result, Some(Ok(page)) if page.total == 0 && page.entries.is_empty())
    }
}

fn panel_with_search_mode(
    state: &AppState,
    theme: tok::Theme,
    dark: bool,
    host_search: bool,
) -> El {
    let panel = layout::full_column("query-history-panel");
    let notice = |key, message: String| {
        typography::secondary_label(theme, message)
            .key(key)
            .w_full()
    };
    if confirmed_empty(state, host_search) {
        return panel
            .children(super::query_history_clear::feedback(state, dark))
            .child(notice(
                "query-history-empty",
                t("query.noHistory").to_owned(),
            ));
    }
    let mut panel = panel
        .child(search_row(
            &state.query_history.search,
            |s: &mut AppState| &mut s.query_history.search,
            dark,
        ))
        .child(scope_row(
            state.query_history.scope,
            |s: &mut AppState, scope| s.query_history.scope = scope,
            dark,
        ))
        .children(super::query_history_clear::feedback(state, dark));
    let (entries, sections, total, current, fallback) = if host_search {
        let Some(response) = state.current_toolbar_history_search() else {
            return panel.child(notice(
                "query-history-loading",
                t("query.historyLoading").to_owned(),
            ));
        };
        let page = match response {
            Ok(page) => page,
            Err(error) => {
                let key = match error {
                    ToolbarQueryHistorySearchError::SessionChanged => {
                        "query.historyOpenConnectionUnavailable"
                    }
                    ToolbarQueryHistorySearchError::InvalidSearch
                    | ToolbarQueryHistorySearchError::Unavailable => "query.historyLoadFailed",
                };
                return panel.child(notice("query-history-error", t(key).to_owned()));
            }
        };
        let sections = searched_sections(page, t("query.historyUnknownDb"));
        let (current, fallback) = match &page.effective_scope {
            ToolbarQueryHistoryEffectiveScope::Current(database) => (Some(database.clone()), false),
            ToolbarQueryHistoryEffectiveScope::All => (None, false),
            ToolbarQueryHistoryEffectiveScope::AllBecauseCurrentAbsent => (None, true),
        };
        (
            &page.entries,
            sections,
            page.matched_total,
            current,
            fallback,
        )
    } else {
        if state.query_history.pending {
            return panel.child(notice(
                "query-history-loading",
                t("query.historyLoading").to_owned(),
            ));
        }
        let history = match &state.query_history.result {
            Some(Ok(history)) if !history.entries.is_empty() => history,
            Some(Err(error)) => return panel.child(notice("query-history-error", error.clone())),
            _ => {
                return panel.child(notice(
                    "query-history-empty",
                    t("query.noHistory").to_owned(),
                ));
            }
        };
        let selected_database = state
            .query_database_selection()
            .map(|(_, context)| context.current.database)
            .or_else(|| history.current_database.clone());
        let (sections, fallback) = legacy_sections(
            &history.entries,
            selected_database.as_deref(),
            state.query_history.scope,
            &state.query_history.search.text,
            t("query.historyUnknownDb"),
        );
        let current = if state.query_history.scope == HistoryScope::Current && !fallback {
            selected_database
        } else {
            None
        };
        (&history.entries, sections, history.total, current, fallback)
    };
    panel.push_if(fallback, || {
        notice(
            "history-scope-fallback-hint",
            t("query.historyScopeFallbackHint").to_owned(),
        )
    });
    let with_truncation_notice = |panel: El| {
        let shown = entries.len();
        if total > shown as u64 {
            panel.child(notice(
                "query-history-truncated",
                t("query.historyShowingOf")
                    .replace("{shown}", &shown.to_string())
                    .replace("{total}", &total.to_string()),
            ))
        } else {
            panel
        }
    };
    if sections.iter().all(|section| section.items.is_empty()) {
        return with_truncation_notice(panel).child(notice(
            "query-no-history-match",
            t("query.noHistoryMatch").to_owned(),
        ));
    }
    if let Some(database) = current {
        let k = crate::ui::kit::kit(dark);
        panel = panel.child(
            layout::full_row("history-current-db")
                .gap(4.0)
                .px(12.0)
                .py(5.5)
                .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
                .child(typography::caption(k, t("query.database")))
                .child(typography::caption(k, ":"))
                .child(typography::compact(k, database)),
        );
    }
    let mut list = layout::full_column("query-history-list");
    for (index, section) in sections
        .into_iter()
        .filter(|section| !section.items.is_empty())
        .enumerate()
    {
        let mut group = layout::full_column(format!("history-group-{index}"));
        if let Some(label) = section.label {
            let k = crate::ui::kit::kit(dark);
            group = group.child(
                layout::full_row("history-group-label")
                    .px(12.0)
                    .py(4.0)
                    .fill(k.c.layer_02)
                    .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
                    .child(typography::caption(
                        k,
                        format!("{label} ({})", section.items.len()),
                    )),
            );
        }
        for (item_at, (index, toolbar_entry)) in section.items.into_iter().enumerate() {
            let entry = &toolbar_entry.record;
            let preview = entry.sql.split_whitespace().collect::<Vec<_>>().join(" ");
            let mut card = history_entry_content(
                &preview,
                entry.success,
                &toolbar_metadata(toolbar_entry),
                index,
                item_at,
                dark,
            )
            .key(format!("query-history-entry-{index}"))
            .role("button")
            .focusable(true)
            .label(entry.sql.clone());
            if let (Some(owner), Some(connection)) = (
                state.query_editor_viewport(),
                state.desktop_connection.clone(),
            ) {
                let id = entry.id.clone();
                let generation = state.query_history.generation;
                let (primary_owner, primary_connection, primary_id) =
                    (owner.clone(), connection.clone(), id.clone());
                card = card
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        s.apply_toolbar_history(
                            &primary_owner,
                            &primary_connection,
                            generation,
                            &primary_id,
                            tx,
                        );
                    })
                    .on_secondary_press(move |s: &mut AppState, point, _| {
                        let request = HistoryMenu {
                            owner: owner.clone(),
                            connection: connection.clone(),
                            generation,
                            id: id.clone(),
                            point,
                        };
                        if s.owns_history_row(&request) {
                            s.dismiss_query_point_menus();
                            s.set_query_snippet_menu_owner(None);
                            s.query_history.row_epoch = s.query_history.row_epoch.wrapping_add(1);
                            s.query_history.row_menu = Some(request);
                        }
                    });
            }
            group = group.child(card);
        }
        list = list.child(group);
    }
    with_truncation_notice(panel).child(list)
}

/// Look up the clicked database identity at dispatch; never use the list index or display text.
fn select(state: &mut AppState, tx: &mut Tx, epoch: u64, copy: bool) {
    if state.query_history.row_epoch != epoch {
        return;
    }
    let Some(request) = state.active_history_menu() else {
        return;
    };
    let (owner, connection, generation, id) = (
        request.owner.clone(),
        request.connection.clone(),
        request.generation,
        request.id.clone(),
    );
    state.query_history.row_menu = None;
    if copy {
        if let Some(sql) = state.history_record_sql(&id) {
            tx.copy(sql.to_owned());
        }
        return;
    }
    state.apply_toolbar_history(&owner, &connection, generation, &id, tx);
}

/// Rune can deliver a saved dismissal after another popup has taken ownership.
fn dismiss(state: &mut AppState, epoch: u64) {
    if state.query_history.row_epoch == epoch && state.active_history_menu().is_some() {
        state.query_history.row_menu = None;
    }
}

pub(super) fn mount_menu(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(request) = state.active_history_menu() else {
        return;
    };
    let epoch = state.query_history.row_epoch;
    let can_apply = state.can_apply_toolbar_history();
    crate::views::query::query_sidebar_section::history_row_menu(
        request.point,
        can_apply,
        move |s, tx| select(s, tx, epoch, false),
        move |s, tx| select(s, tx, epoch, true),
        move |s: &mut AppState| dismiss(s, epoch),
        dark,
        layer,
    );
}

#[cfg(test)]
mod tests;
