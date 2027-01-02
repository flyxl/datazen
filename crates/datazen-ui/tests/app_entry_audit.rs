
use datazen_ui_api::{ConnectionProfile, DemoAdapter, DESKTOP_NOT_IMPLEMENTED};

use datazen_ui::{AppState, Section};

#[test]
fn host_adapter_list_is_what_the_first_frame_shows() {
    let mut state = AppState::default();
    state.desktop = Box::new(DemoAdapter::with_connections(vec![ConnectionProfile {
        id: "audit-one".into(),
        name: "Audit One".into(),
        engine: "postgres".into(),
        host: None,
    }]));
    state.sync_desktop_connections();

    assert_eq!(state.active, Section::Connections);
    assert_eq!(state.connection.desktop_error, None);
    let connections = state
        .connection.desktop_connections
        .expect("a wired host adapter's list is recorded before the first frame");
    let ids: Vec<&str> = connections.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["audit-one"]);
}

#[test]
fn unwired_adapter_records_its_error_not_a_list() {
    let mut state = AppState::default();
    state.sync_desktop_connections();

    assert_eq!(state.connection.desktop_connections, None);
    assert_eq!(
        state.connection.desktop_error.as_deref(),
        Some(DESKTOP_NOT_IMPLEMENTED)
    );
}

#[test]
fn app_with_adapter_accepts_a_wired_host_adapter() {
    use rune::App;

    let _app: App<AppState> =
        datazen_ui::app_with_adapter(Box::new(DemoAdapter::with_connections(vec![
            ConnectionProfile {
                id: "audit-one".into(),
                name: "Audit One".into(),
                engine: "postgres".into(),
                host: None,
            },
        ])));
}
