//! Bind the migrated React connection card list to Native host state.

use std::{collections::BTreeMap, rc::Rc};

use rune::TextEdit;

use crate::state_def::AppState;
use crate::views::engine_label;
use crate::views::home::connection_card_list::{
    connection_card_list, CardConnectionStatus, ConnectionCardListHostPort, ConnectionCardListVm,
    ConnectionCardVm,
};
use datazen_ui_api::ConnectionProfile;
use rune::El;

pub(super) fn build(state: &AppState, connections: &[ConnectionProfile], dark: bool) -> El {
    let vm = ConnectionCardListVm {
        connections: connections
            .iter()
            .map(|profile| ConnectionCardVm {
                id: profile.id.clone(),
                name: profile.name.clone(),
                engine: profile.engine.clone(),
                host: profile.host.clone(),
                port: None,
                // `ConnectionProfile` deliberately omits database paths from
                // the public summary. Render the same safe engine fallback.
                database: Some(engine_label(&profile.engine)),
                group: group_for(state, &profile.id),
                pinned: false,
                last_connected_at: None,
            })
            .collect(),
        active: connection_statuses(state, connections),
        filter: state.connection_search.clone(),
        expanded: state.connections_show_all,
        can_import: true,
        loading: false,
    };
    let mut host = ConnectionCardListHostPort::<AppState>::default();
    host.on_connect = Some(Rc::new(|state, id| state.open_connection(&id)));
    host.on_new_connection = Some(Rc::new(AppState::open_connection_dialog));
    host.on_import = Some(Rc::new(AppState::open_import_dialog));
    host.on_filter = Some(Rc::new(|state, value| {
        state.connection_search = TextEdit::new(value);
    }));
    host.on_expand = Some(Rc::new(|state, expanded| {
        state.connections_show_all = expanded;
    }));
    host.filter_edit = Some(Rc::new(|state| &mut state.connection_search));
    connection_card_list(&vm, dark, host)
}

fn group_for(state: &AppState, connection_id: &str) -> Option<String> {
    state
        .native_folders
        .view
        .as_ref()?
        .memberships
        .iter()
        .find(|(id, _)| id == connection_id)
        .map(|(_, group)| group.clone())
}

fn connection_statuses(
    state: &AppState,
    connections: &[ConnectionProfile],
) -> BTreeMap<String, CardConnectionStatus> {
    connections
        .iter()
        .map(|profile| {
            let status = if state.connection_is_open(&profile.id) {
                CardConnectionStatus::Connected
            } else if state.connect_loading.is_some()
                && state.connecting_connection_id.as_deref() == Some(profile.id.as_str())
            {
                CardConnectionStatus::Connecting
            } else {
                CardConnectionStatus::Offline
            };
            (profile.id.clone(), status)
        })
        .collect()
}
