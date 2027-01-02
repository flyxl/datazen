
use datazen_ui::AppState;
use datazen_ui_api::{DesktopAdapter, DESKTOP_NOT_IMPLEMENTED};
use rune::App;

#[test]
fn one_cross_platform_assembly_entry_with_native_adapter_injection() {
    let _run: fn() = datazen_ui::run;
    let _app_with_adapter: fn(Box<dyn DesktopAdapter>) -> App<AppState> = datazen_ui::app_with_adapter;
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _run_with_adapter: fn(Box<dyn DesktopAdapter>) = datazen_ui::run_with_adapter;
    }
}

#[test]
fn unwired_platform_port_errors_instead_of_silent_empty_answer() {
    let mut state = AppState::default();
    state.sync_desktop_connections();
    assert!(
        state.connection.desktop_connections.is_none(),
        "no wired backend -> no connection list from the adapter"
    );
    assert_eq!(
        state.connection.desktop_error.as_deref(),
        Some(DESKTOP_NOT_IMPLEMENTED),
        "the port must surface the fixed 'not implemented' error, not an empty answer"
    );
}
