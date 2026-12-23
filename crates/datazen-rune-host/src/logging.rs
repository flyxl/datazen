//! Native GUI process-start console diagnostics. The persisted setting takes
//! effect at the next launch; developers can override it with RUST_LOG.
//! Only explicitly reviewed lifecycle messages reach stderr. On macOS, an
//! established desktop profile also keeps a rolling copy of those messages.

use std::path::Path;

use datazen_ui_api::types::LogLevel;
use tracing::Subscriber;
use tracing_subscriber::{filter, fmt, fmt::MakeWriter, prelude::*, EnvFilter};

const TARGET: &str = "datazen_native_host";

fn subscriber<W>(
    level: LogLevel,
    rust_log: Option<&str>,
    writer: W,
) -> impl Subscriber + Send + Sync
where
    W: for<'a> MakeWriter<'a> + Send + Sync + 'static,
{
    let severity = rust_log
        .filter(|directives| !directives.trim().is_empty())
        .and_then(|directives| EnvFilter::try_new(directives).ok())
        .unwrap_or_else(|| EnvFilter::new(level.as_str()));
    tracing_subscriber::registry().with(severity).with(
        fmt::layer()
            .with_ansi(false)
            .with_writer(writer)
            .with_filter(filter::filter_fn(|metadata| metadata.target() == TARGET)),
    )
}

/// Initialize before opening the live adapter. Only established GUI profiles
/// can opt into the host file sink.
pub fn init(data_dir: &Path, established_gui: bool) -> bool {
    let document = crate::settings::read_log_document(data_dir);
    let level = document
        .as_ref()
        .map(crate::settings::log_level)
        .unwrap_or(LogLevel::Info);
    let rust_log = std::env::var("RUST_LOG").ok();
    #[cfg(target_os = "macos")]
    if established_gui && std::env::args_os().len() == 1 {
        if let Ok(document) = &document {
            if let Some(dir) = configured_log_dir(data_dir, document) {
                if let Ok(writer) = tracing_appender::rolling::Builder::new()
                    .rotation(tracing_appender::rolling::Rotation::DAILY)
                    .filename_prefix("datazen-native")
                    .filename_suffix("log")
                    .max_log_files(7)
                    .build(&dir)
                {
                    use tracing_subscriber::fmt::writer::MakeWriterExt;
                    if tracing::subscriber::set_global_default(subscriber(
                        level,
                        rust_log.as_deref(),
                        std::io::stderr.and(writer),
                    ))
                    .is_err()
                    {
                        return false;
                    }
                    let profile = data_dir
                        .canonicalize()
                        .unwrap_or_else(|_| data_dir.to_owned());
                    let _ = LOG_DIR.set(ActiveLogDir {
                        profile,
                        directory: dir,
                    });
                    return true;
                }
            }
        }
    }
    if tracing::subscriber::set_global_default(subscriber(
        level,
        rust_log.as_deref(),
        std::io::stderr,
    ))
    .is_err()
    {
        return false;
    }
    if document.is_err() {
        unreadable_configuration();
    }
    true
}

#[cfg(target_os = "macos")]
struct ActiveLogDir {
    profile: std::path::PathBuf,
    directory: std::path::PathBuf,
}

#[cfg(target_os = "macos")]
static LOG_DIR: std::sync::OnceLock<ActiveLogDir> = std::sync::OnceLock::new();

#[cfg(target_os = "macos")]
pub(crate) fn default_log_dir(data_dir: &Path) -> Option<std::path::PathBuf> {
    Some(data_dir.canonicalize().ok()?.join("logs"))
}

#[cfg(target_os = "macos")]
fn configured_log_dir(data_dir: &Path, document: &serde_json::Value) -> Option<std::path::PathBuf> {
    let configured = crate::settings::log_path(document);
    if configured.is_empty() {
        private_log_dir(data_dir)
    } else {
        custom_log_dir(configured)
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn revealable_log_dir(data_dir: &Path) -> Option<std::path::PathBuf> {
    let document = crate::settings::read_log_document(data_dir).ok()?;
    let configured = crate::settings::log_path(&document);
    if configured.is_empty() {
        log_dir(data_dir).map(Path::to_owned)
    } else {
        custom_log_dir(configured)
    }
}

#[cfg(target_os = "macos")]
fn private_log_dir(data_dir: &Path) -> Option<std::path::PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    let dir = data_dir.canonicalize().ok()?.join("logs");
    match std::fs::DirBuilder::new().mode(0o700).create(&dir) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(_) => return None,
    }
    let owner = rustix::process::geteuid().as_raw();
    let metadata = dir.symlink_metadata().ok()?;
    if !metadata.is_dir() || metadata.uid() != owner || metadata.mode() & 0o077 != 0 {
        return None;
    }
    safe_log_entries(&dir)?;
    Some(dir)
}

#[cfg(target_os = "macos")]
pub(crate) fn custom_log_dir(path: &str) -> Option<std::path::PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let requested = Path::new(path);
    if !requested.is_absolute() || requested.symlink_metadata().ok()?.file_type().is_symlink() {
        return None;
    }
    let dir = requested.canonicalize().ok()?;
    let metadata = dir.symlink_metadata().ok()?;
    let owner = rustix::process::geteuid().as_raw();
    if !metadata.is_dir() || metadata.uid() != owner {
        return None;
    }
    safe_log_entries(&dir)?;
    Some(dir)
}

#[cfg(target_os = "macos")]
fn safe_log_entries(dir: &Path) -> Option<()> {
    use std::os::unix::fs::MetadataExt;
    let owner = rustix::process::geteuid().as_raw();
    // Refuse pre-existing links or special files before the appender opens
    // or rotates any matching entry.
    for entry in std::fs::read_dir(dir).ok()? {
        let entry = entry.ok()?;
        if entry
            .file_name()
            .to_string_lossy()
            .starts_with("datazen-native.")
        {
            let metadata = entry.path().symlink_metadata().ok()?;
            if !metadata.is_file() || metadata.uid() != owner || metadata.nlink() != 1 {
                return None;
            }
        }
    }
    Some(())
}

#[cfg(target_os = "macos")]
pub(crate) fn log_dir(data_dir: &Path) -> Option<&'static Path> {
    let profile = data_dir.canonicalize().ok()?;
    LOG_DIR
        .get()
        .filter(|active| {
            active.profile == profile
                && active
                    .directory
                    .symlink_metadata()
                    .is_ok_and(|metadata| metadata.is_dir())
        })
        .map(|active| active.directory.as_path())
}

fn unreadable_configuration() {
    tracing::warn!(target: TARGET, "Native settings could not be read; startup diagnostic defaults were applied");
}

/// Does not print the profile path, connection metadata or user content.
pub fn opening_profile() {
    tracing::debug!(target: TARGET, "Opening the native profile");
}

/// The adapter exists and tray initialization has returned; the event loop
/// starts just after this. The tray itself is optional on some desktops.
pub fn start_gui(tray_available: bool) {
    tracing::trace!(target: TARGET, tray_available, "Native tray initialization completed");
    tracing::info!(target: TARGET, "Native GUI is starting");
}

#[cfg(test)]
mod tests {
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
}
