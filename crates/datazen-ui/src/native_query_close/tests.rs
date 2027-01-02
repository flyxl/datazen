use super::*;

fn tabs_with_running_query() -> (AppState, [u32; 4]) {
    let mut state = AppState::default();
    let tabs = std::array::from_fn(|_| state.open_query_tab("Same title").unwrap());
    state.query.query_generation = 8;
    state.query.query_loading = Some(8);
    state.query.native_query = Some(NativeQuery::new(8, tabs[1], "SELECT 1".into()));
    state.query.native_query.as_mut().unwrap().stop_requested = true;
    (state, tabs)
}

fn ids(state: &AppState) -> Vec<u32> {
    state.tabs.tabs().iter().map(|tab| tab.id).collect()
}

#[test]
fn stopping_a_query_does_not_authorize_discarding_its_sql() {
    let (mut state, tabs) = tabs_with_running_query();
    let id = tabs[1];
    assert!(state.select_tab(id));
    state.query.active_editor.sql.insert("SELECT 1");
    assert!(!state.close_tab(id));
    assert!(state.shell.running_close_request.is_some());
    assert!(!state.unsaved_close_active());
    state.answer_running_execution_close(true);
    assert!(!state.finish_running_query(8, true));
    assert!(state.unsaved_close_active());
    assert_eq!(state.query.active_editor.sql.doc(), "SELECT 1");
}

#[test]
fn cancelling_window_close_keeps_the_exact_running_query_and_tabs() {
    let (mut state, tabs) = tabs_with_running_query();
    state.request_main_window_close(&mut Tx::default());
    assert!(state.running_close_targets_window());
    assert_eq!(
        state
            .shell.running_close_request
            .as_ref()
            .map(|ask| ask.pane_id.as_str()),
        Some("8")
    );
    state.answer_running_execution_close(false);
    assert!(!state.running_close_targets_window());
    assert!(state.native_query_running_in(tabs[1]));
    assert_eq!(ids(&state), tabs);
}

#[test]
fn manual_stop_rejection_preserves_a_window_close_awaiting_confirmation() {
    let (mut state, _) = tabs_with_running_query();
    state.request_main_window_close(&mut Tx::default());
    state.note_query_stop_rejected(8);
    assert!(state.shell.running_close_request.is_some());
    assert!(state.running_close_targets_window());
    assert!(!state.query.native_query.as_ref().unwrap().stop_requested);
}

#[test]
fn late_stop_rejection_only_notifies_its_parked_editor() {
    let (mut state, tabs) = tabs_with_running_query();
    assert!(state.select_tab(tabs[2]));
    state.query.active_editor.results.notice = Some("visible notice".into());
    state.note_query_stop_rejected(8);
    assert_eq!(state.query.active_editor.results.notice.as_deref(), Some("visible notice"));
    assert!(state.select_tab(tabs[1]));
    assert_eq!(
        state.query.active_editor.results.notice.as_deref(),
        Some("The database did not accept the query stop.")
    );
}

#[test]
fn only_the_exact_confirmed_terminal_releases_a_window_close() {
    for (generation, terminal, expected) in [(7, true, false), (8, false, false), (8, true, true)] {
        let (mut state, tabs) = tabs_with_running_query();
        state.request_main_window_close(&mut Tx::default());
        state.answer_running_execution_close(true);
        assert_eq!(state.finish_running_query(generation, terminal), expected);
        assert_eq!(ids(&state), tabs);
    }
}

#[test]
fn cancelling_batch_keeps_neighbors_and_a_later_single_close_stays_single() {
    let (mut state, tabs) = tabs_with_running_query();
    state.ask_before_closing_tab_batch(tabs[1], tabs.to_vec());
    assert_eq!(ids(&state), tabs);
    state.answer_running_execution_close(false);
    assert_eq!(ids(&state), tabs);
    assert!(state.query.native_query.as_ref().unwrap().close_intent.is_none());

    assert!(!state.close_tab(tabs[1]));
    state.answer_running_execution_close(true);
    assert_eq!(ids(&state), tabs);
    state.finish_running_query(8, true);
    assert_eq!(ids(&state), [tabs[0], tabs[2], tabs[3]]);
}

#[test]
fn accepted_batch_waits_for_exact_stop_and_keeps_new_or_edited_tabs() {
    let (mut state, tabs) = tabs_with_running_query();
    state.ask_before_closing_tab_batch(tabs[1], tabs.to_vec());
    state.answer_running_execution_close(true);
    state.finish_running_query(7, true);
    assert_eq!(ids(&state), tabs);
    assert!(state.select_tab(tabs[2]));
    state.query.active_editor.sql.insert("Edited while the stop was pending");
    let new = state.open_query_tab("Same title").unwrap();
    state.active = Section::Dashboards;

    state.finish_running_query(8, true);
    assert_eq!(ids(&state), [tabs[2], new]);
    assert_eq!(state.active, Section::Dashboards);
    assert!(state.select_tab(tabs[2]));
    assert_eq!(state.query.active_editor.sql.doc(), "Edited while the stop was pending");
}

#[test]
fn retired_workspace_lease_prevents_old_batch_closing_reused_tab_ids() {
    let (mut state, tabs) = tabs_with_running_query();
    state.ask_before_closing_tab_batch(tabs[1], tabs.to_vec());
    state.answer_running_execution_close(true);
    state.query.query_editor_tabs.tab_session = Rc::new(());
    state.finish_running_query(8, true);
    assert_eq!(ids(&state), tabs);
}

#[test]
fn pending_connection_switch_survives_a_confirmed_close_receipt() {
    let (mut state, tabs) = tabs_with_running_query();
    state.connection.desktop_connection = Some("first".into());
    state.connection.navigator_value_search_session_generation = Some(3);
    state.ask_before_closing_tab_batch(tabs[1], tabs.to_vec());
    state.answer_running_execution_close(true);
    state.connection.connect_loading = Some(23);
    state.table.read_generation = 23;

    state.finish_running_query(8, true);
    assert_eq!(ids(&state), tabs);
    assert_eq!(state.query.query_generation, 8);
    assert_eq!(state.table.read_generation, 23);
    assert_eq!(state.connection.connect_loading, Some(23));

    state.deliver_host_job(datazen_ui_api::AdapterDelivery::ConnectionOpened {
        generation: 23,
        id: "second".into(),
        catalog: Ok(datazen_ui_api::Catalog {
            databases: Vec::new(),
        }),
    });
    assert_eq!(state.connection.desktop_connection.as_deref(), Some("second"));
    assert_eq!(state.connection.navigator_value_search_session_generation, Some(23));
}

#[test]
fn old_stop_cannot_close_tabs_after_a_completed_switch_or_reconnect() {
    for next_connection in ["second", "first"] {
        let (mut state, tabs) = tabs_with_running_query();
        state.connection.desktop_connection = Some("first".into());
        state.connection.navigator_value_search_session_generation = Some(3);
        state.ask_before_closing_tab_batch(tabs[1], tabs.to_vec());
        state.answer_running_execution_close(true);
        state.table.read_generation = 23;
        state.deliver_host_job(datazen_ui_api::AdapterDelivery::ConnectionOpened {
            generation: 23,
            id: next_connection.into(),
            catalog: Ok(datazen_ui_api::Catalog {
                databases: Vec::new(),
            }),
        });

        state.finish_running_query(8, true);
        assert_eq!(ids(&state), tabs);
        assert_eq!(state.connection.desktop_connection.as_deref(), Some(next_connection));
        assert_eq!(state.connection.navigator_value_search_session_generation, Some(23));
        assert_eq!(state.table.read_generation, 23);
    }
}

#[test]
fn terminal_stop_restores_focus_only_when_it_removed_the_focused_tab() {
    for use_tab_focus in [true, false] {
        let (mut state, tabs) = tabs_with_running_query();
        state.select_tab(tabs[1]);
        let mut rt = rune::Runtime::new(
            state,
            crate::app::view,
            (1440.0, 900.0),
            rune::Env::new(false, 1.0),
        );
        rt.frame(0.0);
        let close = format!("tab-close-{}", tabs[1]);
        let old_focus = if use_tab_focus {
            close.as_str()
        } else {
            "theme-toggle-button"
        };
        rt.update(|state, tx| {
            state.close_tab(tabs[1]);
            state.answer_running_execution_close(true);
            tx.focus(old_focus, true);
        });
        rt.frame(0.0);
        let focused = |rt: &rune::Runtime<AppState>| {
            rt.elements()
                .into_iter()
                .find(|node| node.focused && !node.exiting)
                .and_then(|node| node.key)
        };
        assert_eq!(focused(&rt).as_deref(), Some(old_focus));

        rt.update(|state, tx| state.finish_running_query_in_window(8, tx));
        rt.frame(0.0);
        assert!(!ids(&rt.state).contains(&tabs[1]));
        let survivor = format!("tab-{}", tabs[0]);
        let expected = if use_tab_focus {
            survivor.as_str()
        } else {
            old_focus
        };
        assert_eq!(focused(&rt).as_deref(), Some(expected));
    }
}
