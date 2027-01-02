
use datazen_ui_api::{DesktopAdapter, UnimplementedAdapter};
use rune::App;

use datazen_ui::{AppState, Section};

#[test]
fn launch_surface_is_reexported_at_crate_root() {
    let run: fn() = datazen_ui::run;
    let app_with_adapter: fn(Box<dyn DesktopAdapter>) -> App<AppState> =
        datazen_ui::app_with_adapter;
    #[cfg(not(target_arch = "wasm32"))]
    let run_with_adapter: fn(Box<dyn DesktopAdapter>) = datazen_ui::run_with_adapter;
    #[cfg(not(target_arch = "wasm32"))]
    let _ = run_with_adapter;
    let _ = (run, app_with_adapter);
}

#[test]
fn app_with_adapter_builds_without_a_window() {
    let _app: App<AppState> = datazen_ui::app_with_adapter(Box::new(UnimplementedAdapter));
}

#[test]
fn init_state_consults_adapter_before_first_frame() {
    let state = datazen_ui::app::init_state();
    assert_eq!(state.active, Section::Connections);
    assert_eq!(state.connection.desktop_error, None);
    let connections = state
        .connection.desktop_connections
        .expect("init_state lists the adapter's connections before the first frame");
    let ids: Vec<&str> = connections.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["local", "replica"]);
}
