//! Bind the migrated React connection card list to Native host state.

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
    // Preserve the first match if a profile occurs in multiple memberships.
    let mut groups = HashMap::new();
    if let Some(view) = &state.native_folders.view {
        for (id, group) in &view.memberships {
            groups.entry(id).or_insert(group);
        }
    }
    let home = state.active == crate::types::Section::Home;
    let metadata: HashMap<_, _> = state
        .native_folders
        .view
        .as_ref()
        .and_then(|v| v.navigator.as_ref())
        .into_iter()
        .flatten()
        .map(|row| (row.id.as_str(), row))
        .collect();
    let mut vm = ConnectionCardListVm {
        connections: Vec::with_capacity(connections.len()),
        filter: if home {
            TextEdit::default()
        } else {
            state.connection_search.clone()
        },
        expanded: !home && state.connections_show_all,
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
        // Offline is the default. Keep the status map sparse.
        if state.connection_is_open(&id) {
            vm.active
                .insert(id.clone(), CardConnectionStatus::Connected);
        } else if state.connect_loading.is_some()
            && state.connecting_connection_id.as_ref() == Some(&id)
        {
            vm.active
                .insert(id.clone(), CardConnectionStatus::Connecting);
        }
        let entry = metadata.get(id.as_str());
        vm.connections.push(ConnectionCardVm {
            pinned: entry.is_some_and(|row| row.pinned),
            last_connected_at: entry.and_then(|row| row.last_connected_at.clone()),
            group: groups.get(&id).copied().cloned(),
            // The public profile omits database paths. Keep the safe fallback.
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
        if state.active != crate::types::Section::Home {
            state.open_connection(&id);
            return;
        }
        if state.connect_loading.is_some() {
            return;
        }
        // "Open" resumes the existing workspace without reconnecting or resetting its grid.
        if !state.connection_is_open(&id) {
            state.open_connection(&id);
        }
        if state.connect_loading.is_none() && state.connection_is_open(&id) {
            state.select_databases();
        }
    }));
    host.on_new_connection = Some(Rc::new(AppState::open_connection_dialog));
    host.on_import = Some(Rc::new(AppState::open_import_dialog));
    host.on_filter = Some(Rc::new(|state, value| {
        state.connection_search = TextEdit::new(value);
    }));
    host.on_expand = Some(Rc::new(|state, expanded| {
        state.connections_show_all = expanded;
        if state.active == crate::types::Section::Home {
            state.connection_search = TextEdit::default();
            state.select_databases();
        }
    }));
    host.filter_edit = Some(Rc::new(|state| &mut state.connection_search));
    ranked_connection_card_list(&vm, dark, host, &state.recent_connection_ids, home)
}
