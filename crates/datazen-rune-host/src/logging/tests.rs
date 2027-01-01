use super::*;
use std::{
    io::{self, Write},
    sync::{Arc, Mutex},
};

#[cfg(target_os = "macos")]
#[test]
fn log_directory_refuses_links() {
    use std::os::unix::fs::symlink;

    let profile = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let dir = profile.path().join("logs");
    symlink(outside.path(), &dir).unwrap();
    assert!(private_log_dir(profile.path()).is_none());
    std::fs::remove_file(&dir).unwrap();

    let dir = private_log_dir(profile.path()).unwrap();
    let outside_file = outside.path().join("sentinel");
    std::fs::write(&outside_file, "unchanged").unwrap();
    symlink(&outside_file, dir.join("datazen-native.2026-12-10.log")).unwrap();
    assert!(private_log_dir(profile.path()).is_none());
    assert_eq!(std::fs::read_to_string(outside_file).unwrap(), "unchanged");
}

#[cfg(target_os = "macos")]
#[test]
fn selected_log_directory_is_resolved_without_following_directory_links() {
    use std::os::unix::fs::symlink;

    let profile = tempfile::tempdir().unwrap();
    let selected = profile.path().join("selected logs");
    std::fs::create_dir(&selected).unwrap();
    assert_eq!(
        custom_log_dir(selected.to_str().unwrap()),
        Some(selected.canonicalize().unwrap())
    );
    assert!(custom_log_dir("relative/logs").is_none());

    let alias = profile.path().join("alias");
    symlink(&selected, &alias).unwrap();
    assert!(custom_log_dir(alias.to_str().unwrap()).is_none());

    let outside = tempfile::tempdir().unwrap();
    let sentinel = outside.path().join("sentinel");
    std::fs::write(&sentinel, "unchanged").unwrap();
    symlink(&sentinel, selected.join("datazen-native.previous.log")).unwrap();
    assert!(custom_log_dir(selected.to_str().unwrap()).is_none());
    assert_eq!(std::fs::read_to_string(sentinel).unwrap(), "unchanged");
}

#[cfg(target_os = "macos")]
#[test]
fn startup_uses_the_saved_log_directory_and_keeps_default_private() {
    let profile = tempfile::tempdir().unwrap();
    let default = configured_log_dir(profile.path(), &serde_json::json!({})).unwrap();
    assert_eq!(default, profile.path().canonicalize().unwrap().join("logs"));
    use std::os::unix::fs::MetadataExt;
    assert_eq!(default.metadata().unwrap().mode() & 0o777, 0o700);

    let custom = profile.path().join("custom");
    std::fs::create_dir(&custom).unwrap();
    let document = serde_json::json!({ "logPath": custom.to_string_lossy() });
    assert_eq!(
        configured_log_dir(profile.path(), &document),
        Some(custom.canonicalize().unwrap())
    );
    std::fs::write(
        crate::settings::settings_path(profile.path()),
        serde_json::to_vec(&document).unwrap(),
    )
    .unwrap();
    assert_eq!(
        revealable_log_dir(profile.path()),
        Some(custom.canonicalize().unwrap())
    );
}

#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Vec<u8>>>);

impl Write for Capture {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

// A new scoped subscriber is the startup boundary; don't mutate globals.
fn run_startup(data_dir: &Path, rust_log: Option<&str>) -> String {
    let document = crate::settings::read_log_document(data_dir);
    let level = document
        .as_ref()
        .map(crate::settings::log_level)
        .unwrap_or(LogLevel::Info);
    let capture = Capture::default();
    let writer = capture.clone();
    tracing::subscriber::with_default(
        subscriber(level, rust_log, move || writer.clone()),
        || {
            if document.is_err() {
                unreadable_configuration();
            }
            opening_profile();
            start_gui(true);
            tracing::error!(target: "unreviewed_driver", "UNREVIEWED PRIVATE DRIVER EVENT");
        },
    );
    let bytes = capture.0.lock().unwrap().clone();
    let output = String::from_utf8(bytes).unwrap();
    assert!(!output.contains("UNREVIEWED PRIVATE DRIVER EVENT"));
    output
}

#[test]
fn startup_filters_real_native_messages_and_keeps_other_targets_out() {
    let dir = tempfile::tempdir().unwrap();
    let initial = run_startup(dir.path(), None);
    assert!(initial.contains("Native GUI is starting"));
    assert!(!initial.contains("Opening the native profile"));
    assert!(!initial.contains("Native tray initialization completed"));

    let path = crate::settings::settings_path(dir.path());
    std::fs::write(&path, r#"{"logLevel":"warn"}"#).unwrap();
    let warn = run_startup(dir.path(), None);
    assert!(
        warn.is_empty(),
        "Warn hides the real Info/Debug/Trace messages: {warn}"
    );
    assert!(
        run_startup(dir.path(), Some("trace")).contains("Native tray initialization completed")
    );
    assert!(
        run_startup(dir.path(), Some("[[")).is_empty(),
        "invalid override falls back to Warn"
    );

    std::fs::write(&path, r#"{"logLevel":"debug"}"#).unwrap();
    let debug = run_startup(dir.path(), None);
    assert!(debug.contains("Opening the native profile"));
    assert!(debug.contains("Native GUI is starting"));
    assert!(!debug.contains("Native tray initialization completed"));
}

#[test]
fn startup_falls_back_without_rewriting_the_broken_profile() {
    let dir = tempfile::tempdir().unwrap();
    let path = crate::settings::settings_path(dir.path());
    for malformed in ["{abcdef", "  ", "[]"] {
        std::fs::write(&path, malformed).unwrap();
        let output = run_startup(dir.path(), None);
        assert!(output.contains("Native settings could not be read"));
        assert!(output.contains("Native GUI is starting"));
        assert!(!output.contains("Opening the native profile"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), malformed);
    }
}
