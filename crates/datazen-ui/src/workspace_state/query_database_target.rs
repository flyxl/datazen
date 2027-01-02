use crate::{state_def::AppState, types::Section};
use datazen_ui_api::NativeQueryDatabase;

pub(super) fn resolve(state: &AppState) -> Option<NativeQueryDatabase> {
    let tab = state.tabs.selected_query()?;
    state
        .query.query_database_targets
        .get(&tab.id)
        .cloned()
        .or_else(|| {
            state
                .query_database_selection()
                .map(|(_, context)| context.current)
        })
        .or_else(|| {
            if state.active != Section::Workspace
                || state.connection.connect_loading.is_some()
                || !state.query_editor_matches_connection()
            {
                return None;
            }
            let target = state.desktop.native_from_catalog_target()?;
            (state.connection.desktop_connection.as_deref() == Some(target.connection_id.as_str()))
                .then_some(target)
        })
}
