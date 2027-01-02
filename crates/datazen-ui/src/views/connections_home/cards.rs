
use std::{collections::HashMap, rc::Rc};

use rune::TextEdit;

use crate::state_def::AppState;
use crate::views::engine_label;
use crate::views::home::connection_card_list::{
    ranked_connection_card_list, CardConnectionStatus, ConnectionCardListHostPort,
    ConnectionCardListVm, ConnectionCardVm,
};
use datazen_ui_api::ConnectionProfile;
use rune::El;

pub(in crate::views) fn build(
    state: &AppState,
    connections: Vec<ConnectionProfile>,
    dark: bool,
) -> El {
    let mut groups = HashMap::new();
    if let Some(view) = &state.connection.native_folders.view {
        for (id, group) in &view.memberships {
            groups.entry(id).or_insert(group);
        }
    }
    let metadata: HashMap<_, _> = state
        .connection.native_folders
        .view
        .as_ref()
        .and_then(|v| v.navigator.as_ref())
        .into_iter()
        .flatten()
        .map(|row| (row.id.as_str(), row))
        .collect();
    let mut vm = ConnectionCardListVm {
        connections: Vec::with_capacity(connections.len()),
        filter: state.connection.connection_search.clone(),
        expanded: state.connection.connections_show_all,
        can_import: true,
        ..Default::default()
    };
    for ConnectionProfile {
        id,
        name,
        engine,
        host,
    } in connections
    {
        if state.connection_is_open(&id) {
            vm.active
                .insert(id.clone(), CardConnectionStatus::Connected);
        } else if state.connection.connect_loading.is_some()
            && state.connection.connecting_connection_id.as_ref() == Some(&id)
        {
            vm.active
                .insert(id.clone(), CardConnectionStatus::Connecting);
        }
        let entry = metadata.get(id.as_str());
        vm.connections.push(ConnectionCardVm {
            pinned: entry.is_some_and(|row| row.pinned),
            last_connected_at: entry.and_then(|row| row.last_connected_at.clone()),
            group: groups.get(&id).copied().cloned(),
            database: Some(engine_label(&engine)),
            id,
            name,
            engine,
            host,
            ..Default::default()
        });
    }
    let mut host = ConnectionCardListHostPort::<AppState>::default();
    host.on_connect = Some(Rc::new(|state, id| {
        if state.connection.connect_loading.is_some() {
            return;
        }
        if !state.connection_is_open(&id) {
            state.open_connection(&id);
        }
        if state.connection.connect_loading.is_none() && state.connection_is_open(&id) {
            state.select_databases();
        }
    }));
    host.on_new_connection = Some(Rc::new(AppState::open_connection_dialog));
    host.on_import = Some(Rc::new(AppState::open_import_dialog));
    host.on_filter = Some(Rc::new(|state, value| {
        state.connection.connection_search = TextEdit::new(value);
    }));
    host.on_expand = Some(Rc::new(|state, expanded| {
        state.connection.connections_show_all = expanded;
    }));
    host.filter_edit = Some(Rc::new(|state| &mut state.connection.connection_search));
    ranked_connection_card_list(&vm, dark, host, &state.connection.recent_connection_ids)
}
