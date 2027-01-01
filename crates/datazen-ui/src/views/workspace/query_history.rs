//! Render the native host's connection-scoped history without doing IO during a frame.
use crate::query_history_state::HistoryMenu;
use crate::state_def::AppState;
use crate::support::formatters::{format_last_connected, parse_zoned_instant};
use crate::ui::prelude::*;
use crate::views::query::query_sidebar_section::{
    history::{group_history, history_entry_content, scope_row, search_row},
    HistoryEntryVm, HistoryScope, HistorySection, QuerySidebarAction, QuerySidebarActionFn,
    SearchEditFn, SidebarSectionVm,
};
use datazen_ui_api::{
    ToolbarQueryHistoryEffectiveScope, ToolbarQueryHistoryEntry, ToolbarQueryHistorySearchError,
};
use rune::tok;
use std::{collections::HashMap, rc::Rc};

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
    // In React, search and Current/All exist only when history exists. Hide
    // them only after the exact connection's live reply establishes zero
    // entries, not while loading or when a search has no matching rows.
    let confirmed_empty = if host_search {
        matches!(state.current_toolbar_history_search(), Some(Ok(page)) if page.connection_total == 0)
    } else {
        !state.query_history.pending
            && matches!(&state.query_history.result, Some(Ok(page)) if page.total == 0 && page.entries.is_empty())
    };
    if confirmed_empty {
        return panel
            .children(super::query_history_clear::feedback(state, dark))
            .child(notice("query-history-empty", t("query.noHistory").to_owned()));
    }
    let mut vm = SidebarSectionVm {
        history_scope: state.query_history.scope,
        history_search: state.query_history.search.clone(),
        ..SidebarSectionVm::default()
    };
    let action: Option<QuerySidebarActionFn<AppState>> = Some(Rc::new(|state, action| {
        if let QuerySidebarAction::SetHistoryScope(scope) = action {
            state.query_history.scope = scope;
        }
    }));
    let search: SearchEditFn<AppState> = Rc::new(|state| &mut state.query_history.search);
    let mut panel = panel
        .child(search_row(&vm, &action, Some(search), dark))
        .child(scope_row(&vm, &action, dark))
        .children(super::query_history_clear::feedback(state, dark));
    let as_vm = |entry: &ToolbarQueryHistoryEntry| HistoryEntryVm {
        id: entry.record.id.clone(),
        sql: entry.record.sql.clone(),
        database: entry.record.database.clone(),
        success: entry.record.success,
        executed_at: entry.record.executed_at.clone(),
        execution_time_ms: entry.execution_time_ms,
        rows_affected: entry.rows_affected,
    };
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
        let (sections, current, fallback) = match &page.effective_scope {
            ToolbarQueryHistoryEffectiveScope::Current(database) => (
                vec![HistorySection {
                    key: "current".into(),
                    label: None,
                    items: page.entries.iter().map(as_vm).collect(),
                }],
                Some(database.clone()),
                false,
            ),
            ToolbarQueryHistoryEffectiveScope::All
            | ToolbarQueryHistoryEffectiveScope::AllBecauseCurrentAbsent => {
                // The worker already applied scope and search across the full
                // connection. Group only the returned entries in host order.
                let sections = page
                    .groups
                    .iter()
                    .enumerate()
                    .map(|(index, group)| HistorySection {
                        key: format!("searched-{index}"),
                        label: Some(
                            group
                                .database
                                .as_deref()
                                .unwrap_or_else(|| t("query.historyUnknownDb"))
                                .to_owned(),
                        ),
                        items: page
                            .entries
                            .iter()
                            .filter(|entry| entry.record.database == group.database)
                            .map(as_vm)
                            .collect(),
                    })
                    .collect();
                (
                    sections,
                    None,
                    matches!(
                        &page.effective_scope,
                        ToolbarQueryHistoryEffectiveScope::AllBecauseCurrentAbsent
                    ),
                )
            }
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
        vm.selected_database = state
            .query_database_selection()
            .map(|(_, context)| context.current.database)
            .or_else(|| history.current_database.clone());
        vm.history = history.entries.iter().map(as_vm).collect();
        let groups = group_history(&vm.history, t("query.historyUnknownDb"));
        let fallback = vm.scope_fallback(&groups);
        let current = if vm.history_scope == HistoryScope::Current && !fallback {
            vm.selected_database.clone()
        } else {
            None
        };
        (
            &history.entries,
            vm.sections(&groups),
            history.total,
            current,
            fallback,
        )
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
    let indexed = entries
        .iter()
        .enumerate()
        .map(|(index, entry)| (entry.record.id.as_str(), (index, entry)))
        .collect::<HashMap<_, _>>();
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
        for (item_at, vm_entry) in section.items.into_iter().enumerate() {
            let Some(&(index, toolbar_entry)) = indexed.get(vm_entry.id.as_str()) else {
                continue;
            };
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
mod tests {
    use super::*;
    use datazen_ui_api::{QueryHistoryRecord, QueryHistorySnapshot, WorkspaceApi};
    use rune::PointerPress;

    #[test]
    fn no_match_retains_the_loaded_snapshot_truncation_notice() {
        let mut state = AppState::default();
        state.active = crate::types::Section::Workspace;
        state.workspace.connect("local").unwrap();
        state.desktop_connection = Some("history-owner".into());
        state.open_query_tab("Query").unwrap();
        state.select_query_sidebar(crate::types::QuerySidebarPanel::History);
        let record = ToolbarQueryHistoryEntry {
            record: QueryHistoryRecord {
                id: "actual-loaded-row".into(),
                database: None,
                executed_at: "2026-01-01T00:00:00Z".into(),
                sql: "SELECT 1".into(),
                success: true,
                error_message: None,
            },
            execution_time_ms: 5,
            rows_affected: Some(1),
        };
        state.query_history.search = rune::TextEdit::new("absent statement");
        state.query_history.pending = false;
        state.query_history.result = Some(Ok(QueryHistorySnapshot {
            current_database: None,
            entries: vec![record.clone()],
            total: 80,
        }));

        // Explicit legacy lane, including hosts without full-range search.
        let mut rt = rune::Runtime::new(
            state,
            |s, _| panel_with_search_mode(s, tok::theme(false), false, false),
            (960.0, 640.0),
            rune::Env {
                system_dark: false,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        assert!(rt.find("query-no-history-match").is_some());
        assert!(rt.find("query-history-truncated").is_some());
        assert!(rt.find("query-history-list").is_none());
        for key in ["query-history-search", "history-scope-current", "history-scope-all"] {
            assert!(rt.find(key).is_some(), "existing history always permits changing {key}");
        }

        rt.update(|state, _| {
            state
                .query_history
                .result
                .as_mut()
                .unwrap()
                .as_mut()
                .unwrap()
                .total = 1;
        });
        rt.frame(0.0);
        assert!(rt.find("query-no-history-match").is_some());
        assert!(rt.find("query-history-truncated").is_none());

        rt.update(|state, _| {
            let retired = state.query_history.generation;
            state.query_history.reset();
            state.query_history.pending = true;
            state.query_history.deliver(
                retired,
                Ok(QueryHistorySnapshot {
                    current_database: None,
                    entries: vec![record],
                    total: 80,
                }),
            );
        });
        rt.frame(0.0);
        assert!(rt.find("query-history-loading").is_some());
        assert!(rt.find("query-history-truncated").is_none());
        assert!(rt.find("query-history-search").is_some());

        rt.update(|state, _| {
            state.query_history.pending = false;
            state.query_history.result = Some(Err("synthetic read failure".into()));
        });
        rt.frame(0.0);
        assert!(rt.find("query-history-error").is_some());
        assert!(rt.find("query-history-truncated").is_none());
        assert!(rt.find("query-history-search").is_some());

        rt.update(|state, _| {
            state.query_history.result = Some(Ok(QueryHistorySnapshot {
                current_database: None,
                entries: Vec::new(),
                total: 0,
            }));
        });
        rt.frame(0.0);
        assert!(rt.find("query-history-empty").is_some());
        assert!(rt.find("query-history-truncated").is_none());
        for key in ["query-history-search", "history-scope-current", "history-scope-all"] {
            assert!(rt.find(key).is_none(), "an unchanged empty connection has no {key}");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn typed_no_matches_does_not_report_unfiltered_inventory_as_hidden_matches() {
        use datazen_ui_api::{ToolbarQueryHistoryGroup, ToolbarQueryHistorySearchPage};
        let mut state = AppState::default();
        state.workspace.connect("local").unwrap();
        state.desktop_connection = Some("history-owner".into());
        state.open_query_tab("Query").unwrap();
        state.select_query_sidebar(crate::types::QuerySidebarPanel::History);
        state.query_history.search = rune::TextEdit::new("does not match");
        state.install_toolbar_history_search_fixture(Ok(ToolbarQueryHistorySearchPage {
            effective_scope: ToolbarQueryHistoryEffectiveScope::Current("main".into()),
            groups: vec![ToolbarQueryHistoryGroup {
                database: Some("main".into()),
                total: 80,
            }],
            connection_total: 80,
            matched_total: 0,
            entries: vec![],
        }));
        let mut rt = rune::Runtime::new(
            state,
            crate::view,
            (960.0, 640.0),
            rune::Env {
                system_dark: false,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        assert!(rt.find("query-no-history-match").is_some());
        assert!(rt.find("query-history-truncated").is_none());
        assert!(rt.find("history-scope-fallback-hint").is_none());
        assert!(rt.find("query-history-list").is_none());
        for key in ["query-history-search", "history-scope-current", "history-scope-all"] {
            assert!(rt.find(key).is_some(), "search's empty match must not hide {key}");
        }
        rt.update(|state, _| {
            state.install_toolbar_history_search_fixture(Ok(ToolbarQueryHistorySearchPage {
                effective_scope: ToolbarQueryHistoryEffectiveScope::AllBecauseCurrentAbsent,
                groups: vec![],
                connection_total: 0,
                matched_total: 0,
                entries: vec![],
            }));
        });
        rt.frame(0.0);
        assert!(rt.find("query-history-empty").is_some());
        assert!(rt.find("history-scope-fallback-hint").is_none());
        for key in ["query-history-search", "history-scope-current", "history-scope-all"] {
            assert!(rt.find(key).is_none(), "confirmed empty history hides {key}");
        }
    }

    #[test]
    fn metadata_preserves_reported_zero_and_omits_unknown_and_unexpected_timestamp() {
        let mut entry = ToolbarQueryHistoryEntry {
            record: QueryHistoryRecord {
                id: "entry".into(),
                database: None,
                sql: String::new(),
                executed_at: "/not/a/timestamp".into(),
                success: false,
                error_message: Some("existing legacy error".into()),
            },
            execution_time_ms: 0,
            rows_affected: None,
        };
        assert_eq!(toolbar_metadata(&entry), vec!["0ms".to_owned()]);
        entry.rows_affected = Some(0);
        let reported = t("query.historyRows").replace("{count}", "0");
        assert_eq!(
            toolbar_metadata(&entry),
            vec!["0ms".to_owned(), reported.clone()]
        );
        entry.execution_time_ms = 372;
        entry.record.executed_at = "2026-01-01T00:00:00Z".into();
        let local = format_last_connected(Some(&entry.record.executed_at));
        assert_eq!(
            toolbar_metadata(&entry),
            vec!["372ms".to_owned(), reported.clone(), local]
        );
    }

    #[test]
    fn delayed_history_dismissal_cannot_close_its_successor() {
        let mut state = AppState::default();
        state.workspace.connect("local").unwrap();
        state.desktop_connection = Some("history-owner".into());
        state.open_query_tab("Query").unwrap();
        state.select_query_sidebar(crate::types::QuerySidebarPanel::History);
        state.query_history.pending = false;
        state.query_history.result = Some(Ok(QueryHistorySnapshot {
            current_database: None,
            total: 1,
            entries: vec![ToolbarQueryHistoryEntry {
                record: QueryHistoryRecord {
                    id: "actual-history-id".into(),
                    database: None,
                    executed_at: "2026-01-01T00:00:00Z".into(),
                    sql: "SELECT 1".into(),
                    success: true,
                    error_message: None,
                },
                execution_time_ms: 0,
                rows_affected: None,
            }],
        }));
        let point = PointerPress { x: 10.0, y: 20.0 };
        let owner = state.query_editor_viewport().unwrap();
        let generation = state.query_history.generation;
        let request = || HistoryMenu {
            owner: owner.clone(),
            generation,
            point,
            connection: "history-owner".into(),
            id: "actual-history-id".into(),
        };
        state.query_history.row_epoch = 5;
        state.query_history.row_menu = Some(request());
        assert!(state.active_history_menu().is_some());
        // Capture exactly the callback used by the menu at render time. The
        // canvas consumes the old request without advancing History's epoch.
        let delayed = |s: &mut AppState| dismiss(s, 5);
        state.dismiss_query_point_menus();
        state.query_editor_tabs.context_point = Some(point);
        delayed(&mut state);
        assert_eq!(state.query_editor_tabs.context_point, Some(point));

        state.dismiss_query_point_menus();
        state.query_history.row_epoch = 6;
        state.query_history.row_menu = Some(request());
        delayed(&mut state);
        assert!(state.active_history_menu().is_some());
        dismiss(&mut state, 6);
        assert!(state.query_history.row_menu.is_none());
    }
}
