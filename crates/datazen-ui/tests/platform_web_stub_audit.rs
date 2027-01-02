
const STUB_TS: &str = include_str!("../../../packages/frontend/src/platform/web/stub.ts");

const RULING_MAPPING: &str = include_str!("contract-fixtures/platform_web_stub_mapping.md");

const SERVICE_METHOD_DECLS: &[&str] = &[
    "async saveTextWithDialog(",
    "async saveBinaryWithDialog(",
    "async openTextWithDialog(",
    "async openDirectoryWithDialog(",
    "async writeClipboard(",
    "async writeClipboardHtml(",
    "async readClipboard(",
    "async openExternal(",
    "async toggleFullscreen(",
    "async showNotification(",
    "async pickPath(",
    "async getOsPlatform(",
];

const EXPORTED_FACTORIES: &[&str] = &[
    "export function createWebBackendTransportStub(",
    "export function createWebPlatformServices(",
    "export function createWebWindowRouter(",
    "export function createWebEventChannel(",
    "export function assembleWebPlatformStub(",
];

const BROWSER_ONLY_API_IDENTIFIERS: &[&str] = &[
    "clipboard",
    "ClipboardItem",
    "fullscreen",
    "Notification",
    "window.open",
    "WEB_CAPABILITIES",
    "PlatformCapabilities",
];

#[test]
fn react_stub_defines_every_mapped_service_method() {
    for decl in SERVICE_METHOD_DECLS {
        assert!(
            STUB_TS.contains(decl),
            "the ruling maps `{}` but the React source no longer declares it",
            decl
        );
    }
    assert_eq!(
        SERVICE_METHOD_DECLS.len(),
        12,
        "the source has 12 createWebPlatformServices methods, not the brief's 11"
    );
}

#[test]
fn react_stub_defines_every_exported_factory_and_behavior() {
    for factory in EXPORTED_FACTORIES {
        assert!(
            STUB_TS.contains(factory),
            "missing exported factory `{}`",
            factory
        );
    }
    for behavior in [
        "CapabilityUnsupported",
        "navigator.clipboard.writeText",
        "navigator.clipboard.readText",
        "window.open",
        "requestFullscreen",
        "exitFullscreen",
        "new Notification(",
        "createBrowserEventChannel",
        "createBlobTablesExporter",
        "WEB_CAPABILITIES",
    ] {
        assert!(
            STUB_TS.contains(behavior),
            "missing web behavior `{}`",
            behavior
        );
    }
}

#[test]
fn rune_shared_api_has_no_browser_platform_ports() {
    let ports =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../datazen-ui-api/src/ports");
    let mut found_adapter = false;
    for entry in std::fs::read_dir(ports).expect("desktop API directory") {
        let path = entry.expect("desktop port module").path();
        if path.extension().is_some_and(|ext| ext == "rs") {
            let adapter = std::fs::read_to_string(&path).expect("desktop port source");
            found_adapter |= adapter.contains("pub trait DesktopAdapter");
            for ident in BROWSER_ONLY_API_IDENTIFIERS {
                assert!(
                    !adapter.contains(ident),
                    "DesktopAdapter API in {path:?} unexpectedly exposes browser-only `{ident}`",
                );
            }
        }
    }
    assert!(found_adapter, "DesktopAdapter trait must exist");
}

#[test]
fn ruling_mapping_table_lists_every_stub_method() {
    const HEADER: &str = "| React factory / method | Rune counterpart, or honest absence |";
    let start = RULING_MAPPING
        .find(HEADER)
        .expect("ruling must have a mapping table header");
    let after = &RULING_MAPPING[start..];
    let end = after.find("\n\nNote:").expect("mapping table note boundary");
    let table = &after[..end];

    const ROW_MARKERS: &[&str] = &[
        "`createWebPlatformServices.saveTextWithDialog`",
        "`saveBinaryWithDialog` →",
        "`openTextWithDialog` →",
        "`openDirectoryWithDialog` →",
        "`writeClipboard(text)` →",
        "`writeClipboardHtml({html, altText})` →",
        "`readClipboard()` →",
        "`openExternal({url, path})` →",
        "`toggleFullscreen()` →",
        "`showNotification({title, body})` →",
        "`pickPath()` →",
        "`getOsPlatform()` →",
        "`createWebBackendTransportStub`",
        "`createWebWindowRouter`",
        "`createWebEventChannel`",
        "`assembleWebPlatformStub`",
        "`WEB_CAPABILITIES`",
    ];
    for marker in ROW_MARKERS {
        assert!(
            table.contains(marker),
            "mapping table dropped a row for `{}`",
            marker
        );
    }
}
