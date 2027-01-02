
use datazen_ui_api::ports::PreferencesPort;
use datazen_ui_api::{
    ConnectionProfile, DemoAdapter, DesktopAdapter, McpHttpResponse, Setting, UnimplementedAdapter,
    DESKTOP_NOT_IMPLEMENTED,
};
use rune::App;

use datazen_ui::AppState;

#[test]
fn light_surface_is_one_import_point() {
    let unwired: Box<dyn DesktopAdapter> = Box::new(UnimplementedAdapter);
    let host: Box<dyn DesktopAdapter> =
        Box::new(DemoAdapter::with_connections(vec![ConnectionProfile {
            id: "light-one".into(),
            name: "Light One".into(),
            engine: "sqlite".into(),
            host: None,
        }]));
    let _ = (unwired, host);

    let response = McpHttpResponse {
        ok: true,
        status: 200,
        status_text: "OK".into(),
        headers: Vec::new(),
        body: String::new(),
    };
    let status: u16 = response.status;
    assert_eq!(status, 200);

    let setting = Setting::Layout {
        key: "navigator-width".into(),
        value: 260,
    };
    assert_eq!(setting.validate(), Ok(()));
}

#[test]
fn light_crate_does_not_depend_on_the_app_crate() {
    let manifest = include_str!("../../datazen-ui-api/Cargo.toml");
    let offenders: Vec<&str> = manifest
        .lines()
        .map(str::trim)
        .filter(|line| {
            line.starts_with("datazen-ui ")
                || line.starts_with("datazen-ui=")
                || line.starts_with("datazen-ui.")
        })
        .collect();
    assert!(
        offenders.is_empty(),
        "the light surface crate must stay independent of the app graph: {offenders:?}"
    );
}

#[test]
fn capability_bits_are_the_linked_assembly() {
    let is_desktop_build = cfg!(not(target_arch = "wasm32"));

    let run: fn() = datazen_ui::run;
    let app_with_adapter: fn(Box<dyn DesktopAdapter>) -> App<AppState> =
        datazen_ui::app_with_adapter;
    let _ = (run, app_with_adapter);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let run_with_adapter: fn(Box<dyn DesktopAdapter>) = datazen_ui::run_with_adapter;
        let _ = run_with_adapter;
    }
    #[cfg(target_arch = "wasm32")]
    {
        let start: fn() = datazen_ui::start;
        let _ = start;
    }
    let _ = is_desktop_build;
}

#[test]
fn light_consumer_needs_no_app_graph() {
    let unwired = UnimplementedAdapter;
    assert_eq!(
        unwired.read_ui_settings().err().as_deref(),
        Some(DESKTOP_NOT_IMPLEMENTED),
        "an unwired host must surface the fixed error, not an empty answer"
    );

    let oversized = Setting::TablePageSize { rows: 501 };
    assert_eq!(
        oversized.validate(),
        Err("table page size must be 1..=500, got 501".to_string()),
        "the product's validation rules live on the light surface"
    );
}
