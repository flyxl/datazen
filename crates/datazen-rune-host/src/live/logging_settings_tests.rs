#![cfg(target_os = "macos")]

use super::LiveAdapter;
use crate::store::FileConnectionRepository;
use datazen_ui_api::ports::ApplicationPort;
use datazen_ui_api::DesktopAdapter;
use std::sync::Arc;

#[test]
fn native_log_path_persists_owned_directories_and_rejects_invalid_paths_without_writes() {
    let profile = tempfile::tempdir().unwrap();
    let settings_path = crate::settings::settings_path(profile.path());
    std::fs::write(
        &settings_path,
        br#"{"logLevel":"warn","ui":{"theme":"dark"},"other":true}"#,
    )
    .unwrap();
    let repository =
        Arc::new(FileConnectionRepository::open(&profile.path().join("connections.json")).unwrap());
    let mut adapter = LiveAdapter::with_file_repository(repository, profile.path());

    let default = profile.path().canonicalize().unwrap().join("logs");
    let initial = adapter.read_native_log_path().unwrap().unwrap();
    assert_eq!(initial.configured, "");
    assert_eq!(initial.default, default.to_string_lossy());

    let selected = profile.path().join("selected-logs");
    std::fs::create_dir(&selected).unwrap();
    adapter
        .set_native_log_path(selected.to_str().unwrap())
        .unwrap();
    let saved = adapter.read_native_log_path().unwrap().unwrap();
    assert_eq!(saved.configured, selected.to_string_lossy());
    assert!(adapter.supports_native_log_directory());

    let persisted = crate::settings::read_log_document(profile.path()).unwrap();
    assert_eq!(persisted["logLevel"], "warn");
    assert_eq!(persisted["ui"]["theme"], "dark");
    assert_eq!(persisted["other"], true);

    let before = std::fs::read(&settings_path).unwrap();
    assert!(adapter.set_native_log_path("relative/logs").is_err());
    assert_eq!(std::fs::read(&settings_path).unwrap(), before);

    adapter.set_native_log_path("").unwrap();
    assert_eq!(
        adapter.read_native_log_path().unwrap().unwrap().configured,
        ""
    );
}
