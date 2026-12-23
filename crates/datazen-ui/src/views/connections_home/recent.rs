use std::rc::Rc;

use rune::El;

use super::AppState;
use crate::views::home::recent_queries_list::{
    build, RecentQueriesHostPort, RecentQueriesVm, SavedConnectionVm,
};

/// Mount the existing React `RecentQueriesList` Rune port on the connection
/// landing. The list is empty until the host has recent-query rows to project.
pub(in crate::views) fn recent_queries_card(state: &AppState, dark: bool) -> El {
    let connected_owner = state.connected_global_history_owner();
    let vm = RecentQueriesVm {
        saved_connections: state
            .visible_connections()
            .into_iter()
            .map(|profile| SavedConnectionVm {
                id: profile.id,
                name: profile.name,
            })
            .collect(),
        show_empty_state: connected_owner.is_none(),
        copied_sql_id: state.home_copied_id.clone(),
        copied: state.home_copied_until.is_some(),
        now_ms: chrono::Utc::now().timestamp_millis(),
        ..RecentQueriesVm::default()
    };
    let mut host = RecentQueriesHostPort::default();
    if state.desktop.supports_global_query_history() {
        host.on_open_history = Some(match connected_owner {
            Some(owner) => Rc::new(move |state: &mut AppState| {
                state.open_connected_global_query_history(&owner);
            }),
            None => Rc::new(|state: &mut AppState| {
                state.open_global_query_history();
            }),
        });
    }
    build(&vm, dark, host)
}
