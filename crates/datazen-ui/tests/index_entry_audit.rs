
use datazen_ui_api::ports::TablePort;
use datazen_ui_api::{DesktopAdapter, UnimplementedAdapter, DESKTOP_NOT_IMPLEMENTED};
use rune::App;

use datazen_ui::AppState;

#[test]
fn launch_surface_stays_public_at_the_crate_root() {
    let _ = (datazen_ui::app_with_adapter, datazen_ui::run);
    #[cfg(not(target_arch = "wasm32"))]
    let _ = datazen_ui::run_with_adapter;
    let lib_rs = include_str!("../src/lib.rs");
    assert!(
        lib_rs.contains("#[cfg(not(target_arch = \"wasm32\"))]\npub use app::run_with_adapter;")
            && lib_rs.contains("pub use app::{"),
        "the launch surface must remain a public re-export at the crate root"
    );
    assert!(
        lib_rs.contains("pub use bootstrap::start_shared_app_state;"),
        "the bootstrap entry must remain a public re-export at the crate root"
    );
    assert!(
        lib_rs.contains("pub use app::start;"),
        "the wasm entry must remain a public re-export"
    );
}

#[test]
fn crate_root_is_not_a_second_import_point_for_the_light_surface() {
    let lib_rs = include_str!("../src/lib.rs");
    let offenders: Vec<&str> = lib_rs
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("pub use datazen_ui_api"))
        .collect();
    assert!(
        offenders.is_empty(),
        "the light surface lives in the api crate; the app crate root must not re-export it wholesale: {offenders:?}"
    );
}

#[test]
fn native_host_manifest_binds_both_surfaces() {
    let host_manifest = include_str!("../../datazen-rune-host/Cargo.toml");
    let binds_app_graph = host_manifest.contains("datazen-ui = { path");
    let binds_light_surface = host_manifest.contains("datazen-ui-api = { path");
    assert!(
        binds_app_graph && binds_light_surface,
        "the native host must depend on both the app graph and the light surface, like the React desktop host importing '.' and './app'"
    );
}

#[test]
fn contracts_family_members_reach_the_host_through_the_api_crate() {
    let _: fn(Box<dyn DesktopAdapter>) -> App<AppState> = datazen_ui::app_with_adapter;

    let mut unwired = UnimplementedAdapter;
    let refused = unwired.read_table_page("demo.table", 0, 20, None, None);
    assert_eq!(
        refused.err().as_deref(),
        Some(DESKTOP_NOT_IMPLEMENTED),
        "the read-page contract surfaces the fixed error, not an empty page"
    );
}
