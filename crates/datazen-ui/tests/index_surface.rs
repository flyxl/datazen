
use datazen_ui::test_support::*;
use std::collections::BTreeSet;

const REACT_ENTRY: &str = include_str!("../../../packages/frontend/src/index.ts");
const REACT_CAPABILITIES: &str =
    include_str!("../../../packages/frontend/src/platform/capabilities.ts");
const REACT_ENV: &str = include_str!("../../../packages/frontend/src/platform/env.ts");
const REACT_EVENT_BUS: &str = include_str!("../../../packages/frontend/src/lib/crossWindowBus.ts");
const REACT_WINDOW_KIND: &str = include_str!("../../../packages/frontend/src/lib/windowKind.ts");
const RUNE_WINDOW_BOUNDARY: &str =
    include_str!("../../../docs/architecture/frontend/components.md");
const REACT_WAPP_ASSETS: &str =
    include_str!("../../../packages/frontend/src/lib/wappAssetOrigin.ts");
const REACT_UPDATER: &str = include_str!("../../../packages/frontend/src/lib/updater.ts");
const RUNE_LIB: &str = include_str!("../src/lib.rs");
const RUNE_APP_ROOT: &str = include_str!("../src/views/app_root.rs");
const RUNE_BATCH_EXPORT: &str = include_str!("../src/components/connection/batch_export_dialog.rs");
const WAPP_PROTOCOL: &str = include_str!("../../../crates/datazen/src/wapps/protocol.rs");
const WAPP_STATIC: &str = include_str!("../../datazen-server/src/http/wapps_static.rs");

const EXPECTED_ENTRY_EXPORTS: &[&str] = &[
    "AppSettings",
    "DESKTOP_CAPABILITIES",
    "DESKTOP_WAPP_ASSET_RESOLVER",
    "IS_DESKTOP_BUILD",
    "McpHttpStatus",
    "UpdateChannel",
    "WAPP_ASSET_CSP",
    "WAPP_ASSET_PATH_PREFIX",
    "WEB_CAPABILITIES",
    "WEB_WAPP_ASSET_RESOLVER",
    "WindowKind",
    "buildWappAssetSrc",
    "buildWappIconSrc",
    "configureWappAssetResolver",
    "createBrowserEventChannel",
    "currentVariant",
    "getUpdateChannel",
    "getWindowKind",
    "isSafeWappAssetPath",
    "isUpdaterSupported",
    "isValidWappId",
    "manifestBelongsToBuild",
    "parseWappAssetTarget",
    "readManifestVariant",
    "relaunchToApplyUpdate",
    "resetWappAssetResolver",
];

fn react_export_names(src: &str) -> BTreeSet<String> {
    let body = src.split_once("*/").map(|(_, r)| r).unwrap_or(src);
    let mut names = BTreeSet::new();
    let mut in_brace = false;
    let mut buf = String::new();
    for ch in body.chars() {
        match ch {
            '{' => {
                in_brace = true;
                buf.clear();
            }
            '}' => {
                in_brace = false;
                for token in buf.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$')) {
                    if !token.is_empty() && token != "type" && token != "as" {
                        names.insert(token.to_string());
                    }
                }
                buf.clear();
            }
            _ if in_brace => buf.push(ch),
            _ => {}
        }
    }
    names
}

fn rust_const_str(src: &str, name: &str) -> String {
    let marker = format!("const {name}: &str = ");
    let rest = src.split_once(&marker).map(|(_, r)| r).unwrap_or_default();
    let start = rest.find('"').map(|i| i + 1).unwrap_or(0);
    let after_open = &rest[start..];
    let end = after_open.find('"').unwrap_or(after_open.len());
    after_open[..end]
        .lines()
        .map(str::trim)
        .map(|line| line.strip_suffix('\\').unwrap_or(line))
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn react_entry_public_surface_is_exactly_the_sanctioned_set() {
    let actual = react_export_names(REACT_ENTRY);
    let expected: BTreeSet<String> = EXPECTED_ENTRY_EXPORTS
        .iter()
        .map(|s| s.to_string())
        .collect();
    assert_eq!(
        actual, expected,
        "index.ts's re-export surface drifted: the X-class receipt must be refreshed"
    );

    assert!(
        REACT_ENTRY.contains("export * from './platform/contracts';"),
        "the contracts wildcard re-export must stay the one whole-family surface"
    );

    for entry in [".", "./app", "./shell", "./styles.css", "./testing/*"] {
        assert!(
            REACT_ENTRY.contains(&format!("`{entry}`")),
            "the sanctioned entry {entry} must stay documented"
        );
    }
}

#[test]
fn capability_split_has_no_rune_fork_and_rune_carries_the_desktop_superset() {
    assert!(
        REACT_CAPABILITIES.contains("export const DESKTOP_CAPABILITIES"),
        "desktop table"
    );
    assert!(
        REACT_CAPABILITIES.contains("export const WEB_CAPABILITIES"),
        "web table"
    );
    assert!(
        REACT_CAPABILITIES.contains("settingsSections: ALL_SETTINGS_SECTIONS"),
        "full set"
    );
    assert!(
        REACT_CAPABILITIES.contains("updater: true"),
        "desktop updater on"
    );
    assert!(
        REACT_CAPABILITIES.contains("versionSource: 'host-app'"),
        "desktop version source"
    );
    assert!(
        REACT_CAPABILITIES.contains("updater: false"),
        "web updater off"
    );
    assert!(
        REACT_CAPABILITIES.contains("versionSource: 'build-constant'"),
        "web version source"
    );
    let web_sections: BTreeSet<&str> = [
        "general",
        "appearance",
        "dataBrowsing",
        "editor",
        "behavior",
    ]
    .into_iter()
    .collect();

    let rune_sections: BTreeSet<&str> = datazen_ui::settings_state::SETTINGS_SECTIONS
        .iter()
        .map(|def| def.id)
        .collect();
    assert_eq!(rune_sections.len(), 12, "Rune ships the full section table");
    assert!(
        rune_sections.len() > web_sections.len(),
        "desktop table is the superset"
    );
    for id in &web_sections {
        assert!(
            rune_sections.contains(id),
            "web section {id} is in the Rune superset"
        );
    }

    let rune_code: String = RUNE_LIB
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        !rune_code.contains("DESKTOP_CAPABILITIES") && !rune_code.contains("WEB_CAPABILITIES"),
        "datazen-ui must not fork a capability table for a single form"
    );
}

#[test]
fn is_desktop_build_is_a_compile_time_form_flag_in_both_assemblies() {
    let react_code = REACT_ENV
        .split_once("*/")
        .map_or(REACT_ENV, |(_, code)| code)
        .trim();
    assert_eq!(
        react_code, "export const IS_DESKTOP_BUILD = false;",
        "React is now the browser form; its form constant must not be a runtime probe"
    );
    assert!(
        !react_code.contains("__TAURI_INTERNALS__") && !react_code.contains("TAURI_ENV_PLATFORM"),
        "the browser entry must not sniff the native host or old injected platform flag"
    );

    let _ = (datazen_ui::app_with_adapter, datazen_ui::run);
    #[cfg(not(target_arch = "wasm32"))]
    let _ = datazen_ui::run_with_adapter;
    assert!(
        RUNE_LIB.contains("#[cfg(target_arch = \"wasm32\")]\npub use app::start;"),
        "the web entry must be a compile-time-gated re-export"
    );
    assert!(
        RUNE_LIB.contains("#[cfg(not(target_arch = \"wasm32\"))]\npub use app::run_with_adapter;")
            && RUNE_LIB.contains("pub use app::{"),
        "the native launch surface stays a public crate-root re-export"
    );

    use datazen_ui::components::connection::batch_export_dialog::{BatchExportVm, OutputMode};
    let mut vm = BatchExportVm::default();
    assert!(vm.is_desktop);
    vm.reset_on_open();
    assert_eq!(vm.output_mode, OutputMode::Zip);
    vm.is_desktop = false;
    vm.reset_on_open();
    assert_eq!(vm.output_mode, OutputMode::Single);
    assert!(
        RUNE_BATCH_EXPORT.contains("if vm.is_desktop && !vm.has_export_override {"),
        "the cancel-export control must remain guarded by the desktop form and host override"
    );
}

#[test]
fn platform_contract_types_are_reachable_from_the_api_face() {
    fn pin<T>() {}
    pin::<datazen_ui_api::TablePage>();
    pin::<datazen_ui_api::types::AppSettings>();
    pin::<datazen_ui_api::types::McpHttpStatus>();
    pin::<datazen_ui_api::AppSettings>();
    pin::<datazen_ui_api::McpHttpStatus>();

    let mut unwired = datazen_ui_api::UnimplementedAdapter;
    let err = datazen_ui_api::ports::TablePort::read_table_page(
        &mut unwired,
        "demo.table",
        0,
        20,
        None,
        None,
    );
    assert_eq!(
        err.err().as_deref(),
        Some(datazen_ui_api::DESKTOP_NOT_IMPLEMENTED),
        "the read-page contract surfaces the fixed error"
    );
}

fn window_boundary(task: &str) -> &str {
    let key = format!("| `{task}` |");
    let mut rows = RUNE_WINDOW_BOUNDARY
        .lines()
        .filter(|line| line.starts_with(&key));
    let row = rows
        .next()
        .expect("window boundary must have a documented task row");
    assert!(rows.next().is_none(), "duplicate window boundary: {task}");
    row
}

#[test]
fn browser_event_channel_is_an_honest_single_window_gap() {
    let boundary = window_boundary("T437");
    assert!(boundary.contains("packages/frontend/src/lib/crossWindowBus.ts"));
    assert!(boundary.contains("createBrowserEventChannel"));
    assert!(boundary.contains("crates/datazen-ui/src/views/main/main_page.rs"));
    assert!(
        REACT_ENTRY.contains("export { createBrowserEventChannel } from './lib/crossWindowBus';")
    );
    assert!(REACT_EVENT_BUS.contains("export function createBrowserEventChannel()"));
    assert!(REACT_EVENT_BUS.contains("new BroadcastChannel(CHANNEL_NAME)"));
    let main = include_str!("../src/views/main/main_page.rs");
    assert!(main.contains("pub fn main_page("));
    assert!(RUNE_APP_ROOT.contains("main_page(state, cx)"));
    assert!(
        !RUNE_LIB.contains("create_browser_event_channel")
            && !RUNE_LIB.contains("cross_window_bus"),
        "no competing event-bus module may appear in the Rune crate root"
    );

    let mut rt = runtime();
    rt.frame(0.0);
    assert!(
        rt.find("datazen-root").is_some(),
        "the single main window is composed without an event bus"
    );
}

#[test]
fn wapp_asset_resolver_kernel_is_cross_language_pinned() {
    assert!(
        REACT_WAPP_ASSETS.contains("WAPP_ASSET_PATH_PREFIX = '/wapps/'"),
        "path prefix"
    );
    for name in [
        "isValidWappId",
        "isSafeWappAssetPath",
        "parseWappAssetTarget",
        "DESKTOP_WAPP_ASSET_RESOLVER",
        "WEB_WAPP_ASSET_RESOLVER",
        "buildWappAssetSrc",
        "buildWappIconSrc",
        "configureWappAssetResolver",
        "resetWappAssetResolver",
    ] {
        assert!(
            REACT_WAPP_ASSETS.contains(&format!("export function {name}"))
                || REACT_WAPP_ASSETS.contains(&format!("export const {name}")),
            "React wapp asset export missing: {name}"
        );
    }

    for symbol in [
        "pub const ORIGIN_ASSET_CSP",
        "pub const ASSET_CSP",
        "pub fn parse_wapp_origin_path",
        "pub fn parse_datazen_uri",
        "pub fn safe_relative_path",
        "is_valid_wapp_id",
    ] {
        assert!(
            WAPP_PROTOCOL.contains(symbol),
            "Rune kernel symbol missing: {symbol}"
        );
    }
    assert!(
        WAPP_PROTOCOL.contains("const WAPP_ASSET_PATH_PREFIX: &str = \"/wapps/\""),
        "the Rust path prefix must match React's byte-for-byte"
    );

    const CSP_PART_1: &str =
        "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; ";
    const CSP_PART_2: &str = "img-src 'self' data:; font-src 'self'; connect-src 'none'";
    assert!(REACT_WAPP_ASSETS.contains(CSP_PART_1), "React CSP piece 1");
    assert!(REACT_WAPP_ASSETS.contains(CSP_PART_2), "React CSP piece 2");
    assert_eq!(
        rust_const_str(WAPP_PROTOCOL, "ORIGIN_ASSET_CSP"),
        format!("{CSP_PART_1}{CSP_PART_2}"),
        "the web CSP must match across React and the Rust kernel"
    );
    assert!(
        WAPP_STATIC.contains("\"/wapps/{*rest}\""),
        "the web origin must actually serve the resolver's path prefix"
    );
}

#[test]
fn window_kind_routing_is_an_honest_single_window_seam() {
    let boundary = window_boundary("T644");
    assert!(boundary.contains("packages/frontend/src/lib/windowKind.ts"));
    assert!(boundary.contains("getWindowKind()"));
    assert!(boundary.contains("crates/datazen-ui/src/views/app_root.rs"));
    assert!(
        REACT_ENTRY.contains("export { getWindowKind, type WindowKind } from './lib/windowKind';")
    );
    assert!(REACT_WINDOW_KIND.contains("export function getWindowKind(): WindowKind"));
    assert!(REACT_WINDOW_KIND.contains("new URLSearchParams(window.location.search)"));
    assert!(REACT_WINDOW_KIND.contains("params.get('window')"));
    assert!(
        RUNE_APP_ROOT.contains("fn window_content(")
            && RUNE_APP_ROOT.contains("main_page(state, cx)")
    );

    let mut rt = runtime();
    rt.frame(0.0);
    for key in [
        "datazen-root",
        "datazen-titlebar",
        "datazen-body",
        "datazen-page",
    ] {
        assert!(rt.find(key).is_some(), "main-window key present: {key}");
    }
}

#[test]
fn updater_exports_are_host_owned_not_in_the_rune_ui() {
    assert!(
        REACT_UPDATER.contains("app-owned") && REACT_UPDATER.contains("HostSettingsPort"),
        "the updater's host ownership must stay documented"
    );
    for name in [
        "currentVariant",
        "getUpdateChannel",
        "isUpdaterSupported",
        "manifestBelongsToBuild",
        "readManifestVariant",
        "relaunchToApplyUpdate",
    ] {
        assert!(
            REACT_UPDATER.contains(&format!("export function {name}")),
            "React updater export missing: {name}"
        );
    }

    assert!(
        !RUNE_LIB.contains("mod updater") && !RUNE_LIB.contains("pub mod updater"),
        "the app-owned updater must not be re-created inside datazen-ui"
    );
}

#[test]
fn the_type_only_reexports_land_on_the_api_types_face() {
    fn pin<T>() {}
    pin::<datazen_ui_api::types::AppSettings>();
    pin::<datazen_ui_api::types::McpHttpStatus>();
    assert!(
        REACT_ENTRY.contains("export type { AppSettings, McpHttpStatus } from './types/index';"),
        "the type-only re-export line must stay in the barrel"
    );
}
