//! Application profile backups. Restore is queued by Rune and installed before
//! the next Native process opens the profile or constructs a live adapter.

mod format;
mod restore;

use datazen_ui_api::native_app_archive::{Failure, Outcome, Request};
use std::{
    fs::{self, File, OpenOptions},
    io,
    path::{Path, PathBuf},
    sync::{mpsc, Arc, OnceLock},
    time::{Duration, Instant},
};

const PENDING: &str = ".rune-app-restore";

pub struct ProfileArchive {
    root: PathBuf,
    restored: Option<Result<(), Failure>>,
}

impl ProfileArchive {
    pub fn enter(connection_path: &Path) -> io::Result<Option<Self>> {
        static PROCESS_LOCK: OnceLock<File> = OnceLock::new();
        let root = profile_root(connection_path)?;
        let lock = acquire_lock(&root)?;
        let enabled =
            connection_path.file_name().and_then(|name| name.to_str()) == Some("connections.json");
        let restored = if enabled {
            restore::pending(&root)?
        } else {
            None
        };
        // Rune may drop the adapter before an asynchronous writer and the old
        // process have exited. Retain the lock for the process lifetime.
        PROCESS_LOCK
            .set(lock)
            .map_err(|_| io::Error::other("profile already open"))?;
        Ok(enabled.then_some(Self { root, restored }))
    }
}

/// The password-maintenance CLI writes profile files but does not apply an import.
pub fn lock_profile(connection_path: &Path) -> io::Result<File> {
    acquire_lock(&profile_root(connection_path)?)
}

fn profile_root(connection_path: &Path) -> io::Result<PathBuf> {
    let root = connection_path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(root)?;
    fs::canonicalize(root)
}

fn acquire_lock(root: &Path) -> io::Result<File> {
    let name = Path::new(".rune-profile.lock");
    checked_metadata(root, name)?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join(name))?;
    let wait = std::env::var_os("RUNE_RELAUNCH_AFTER").is_some();
    let deadline = Instant::now() + Duration::from_secs(if wait { 10 } else { 0 });
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(lock),
            Err(std::fs::TryLockError::WouldBlock) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(error) => return Err(error.into()),
        }
    }
}

#[derive(Default)]
pub(crate) struct Port {
    archive: Option<Arc<ProfileArchive>>,
    startup: Option<Result<(), Failure>>,
    response: Option<mpsc::Receiver<Result<Outcome, Failure>>>,
}

impl Port {
    pub(crate) fn attach(&mut self, archive: Option<ProfileArchive>) {
        self.archive = archive.map(|mut archive| {
            self.startup = archive.restored.take();
            Arc::new(archive)
        });
    }

    pub(crate) fn available(&self) -> bool {
        self.archive.is_some()
    }

    pub(crate) fn take_startup(&mut self) -> Option<Result<(), Failure>> {
        self.startup.take()
    }

    pub(crate) fn begin(&mut self, request: Request) -> Result<(), Failure> {
        let archive = self
            .archive
            .as_ref()
            .filter(|_| self.response.is_none())
            .ok_or(Failure::Unavailable)?
            .clone();
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("datazen-profile-archive".into())
            .spawn(move || {
                let result = match request {
                    Request::Export { destination } => {
                        format::export(&archive.root, &destination).map(|_| Outcome::Exported)
                    }
                    Request::RestoreOnRestart { source } => {
                        restore::queue(&archive.root, &source).map(|_| Outcome::RestoreQueued)
                    }
                };
                let _ = tx.send(result);
            })
            .map_err(|_| Failure::Unavailable)?;
        self.response = Some(rx);
        Ok(())
    }

    pub(crate) fn poll(&mut self) -> Option<Result<Outcome, Failure>> {
        let outcome = match self.response.as_ref()?.try_recv() {
            Ok(outcome) => outcome,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err(Failure::Unavailable),
        };
        self.response = None;
        Some(outcome)
    }
}

fn io_failure(_: io::Error) -> Failure {
    Failure::Unavailable
}

fn invalid(_: impl std::fmt::Display) -> Failure {
    Failure::InvalidArchive
}

/// Reject inherited symlinks along an owned path. An absent path is ordinary.
fn checked_metadata(root: &Path, relative: &Path) -> io::Result<Option<fs::Metadata>> {
    let mut target = root.to_path_buf();
    let mut parts = relative.components().peekable();
    while let Some(part) = parts.next() {
        target.push(part.as_os_str());
        match fs::symlink_metadata(&target) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink()
                    || (parts.peek().is_some() && !metadata.is_dir())
                {
                    return Err(io::Error::other("invalid profile subpath"));
                }
                if parts.peek().is_none() {
                    return Ok(Some(metadata));
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        }
    }
    Ok(None)
}
