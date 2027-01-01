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
mod tests;
