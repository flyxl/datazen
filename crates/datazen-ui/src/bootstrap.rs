
use crate::state_def::AppState;
use crate::support::value_presentation::register_bundled_contributions::register_bundled_value_presentation_contributions;
use crate::support::value_presentation::registry::ValuePresentationRegistry;
use crate::support::value_presentation::timestamp_contribution::TIMESTAMP_CONTRIBUTION_ID;
use datazen_ui_api::DesktopAdapter;

pub fn start_shared_app_state(adapter: Option<Box<dyn DesktopAdapter>>) -> AppState {
    match adapter {
        Some(adapter) => start_main_window(adapter),
        None => finish_startup(AppState::default()),
    }
}

pub(crate) fn start_main_window(adapter: Box<dyn DesktopAdapter>) -> AppState {
    let mut state = AppState::without_demo_data();
    state.desktop = adapter;
    finish_startup(state)
}

pub(crate) fn finish_startup(mut state: AppState) -> AppState {
    if let Some(version) = state.desktop.native_app_version() {
        state.settings.settings_content.note_app_version(&version);
    }
    state.sync_native_theme_pack();
    register_bundled_value_presentation_contributions(&mut state.settings.value_presentation_registry);
    crate::data_grid::native_column_presentation::initialize(&mut state);
    state.ensure_desktop_connections();
    state
}

pub fn bundled_registry_snapshot(
    state: &AppState,
) -> Option<
    std::rc::Rc<dyn crate::support::value_presentation::contracts::ValuePresentationContribution>,
> {
    state
        .settings.value_presentation_registry
        .get(TIMESTAMP_CONTRIBUTION_ID)
}

#[allow(dead_code)]
fn empty_registry() -> ValuePresentationRegistry {
    ValuePresentationRegistry::new()
}
