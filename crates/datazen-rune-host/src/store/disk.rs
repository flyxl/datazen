//! The sidecar lock spans read, modify and atomic replacement, including password migration.
use super::{ConnectionRepositoryError, FileConnectionRepository, StoreFile};
use std::fs::{self, OpenOptions};
use std::io::ErrorKind;
use std::path::Path;
use tempfile::NamedTempFile;

/// The saved-tunnel and profile writers acquire the same stable sidecars.
#[cfg(unix)]
pub(crate) fn try_catalog_write_lock(path: &Path) -> std::io::Result<std::fs::File> {
    use rustix::fs::{open, Mode, OFlags};
    use std::os::unix::fs::MetadataExt;
    let fd = open(
        path.with_added_extension("lock"),
        OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::RUSR | Mode::WUSR,
    )?;
    let lock = std::fs::File::from(fd);
    let metadata = lock.metadata()?;
    if !metadata.is_file() || metadata.nlink() != 1 {
        return Err(std::io::Error::new(
            ErrorKind::InvalidData,
            "invalid catalog lock",
        ));
    }
    lock.try_lock().map_err(std::io::Error::from)?;
    Ok(lock)
}

#[cfg(unix)]
pub(super) enum ExistingChange<T> {
    Reject,
    Keep(T),
    Write(T),
}

fn io_error(error: std::io::Error) -> ConnectionRepositoryError {
    ConnectionRepositoryError::BackendUnavailable(format!("connection store I/O: {}", error.kind()))
}

impl StoreFile {
    pub(super) fn read(path: &Path) -> Result<Self, ConnectionRepositoryError> {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Ok(Self {
                    groups: Some(Vec::new()),
                    ..Self::default()
                });
            }
            Err(error) => return Err(io_error(error)),
        };
        serde_json::from_slice(&bytes).map_err(|error| {
            ConnectionRepositoryError::BackendUnavailable(format!(
                "parse the connection store at line {}, column {}",
                error.line(),
                error.column()
            ))
        })
    }
}

impl FileConnectionRepository {
    pub(super) fn transaction<T>(
        &self,
        change: impl FnOnce(&mut StoreFile) -> Result<(T, bool), ConnectionRepositoryError>,
    ) -> Result<T, ConnectionRepositoryError> {
        let parent = self
            .path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        fs::create_dir_all(parent).map_err(io_error)?;
        // Lock a stable inode. The JSON file itself is replaced on every write.
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.path.with_added_extension("lock"))
            .map_err(io_error)?;
        lock.lock().map_err(io_error)?;
        let mut store = StoreFile::read(&self.path)?;
        let (value, changed) = change(&mut store)?;
        if changed {
            self.persist_store(parent, &store, || Ok(true))?;
        }
        Ok(value)
    }

    fn persist_store(
        &self,
        parent: &Path,
        store: &StoreFile,
        still_current: impl FnOnce() -> Result<bool, ConnectionRepositoryError>,
    ) -> Result<Option<std::fs::File>, ConnectionRepositoryError> {
        let mut temp = NamedTempFile::new_in(parent).map_err(io_error)?;
        serde_json::to_writer_pretty(temp.as_file_mut(), store).map_err(|_| {
            ConnectionRepositoryError::BackendUnavailable(
                "could not write the connection store".into(),
            )
        })?;
        temp.as_file().sync_all().map_err(io_error)?;
        if !still_current()? {
            return Ok(None);
        }
        temp.persist(&self.path)
            .map(Some)
            .map_err(|error| io_error(error.error))
    }

    #[cfg(unix)]
    pub(super) fn transaction_existing_delete(
        &self,
        change: impl FnOnce(&std::fs::File, &mut StoreFile) -> Result<bool, ConnectionRepositoryError>,
    ) -> Result<bool, ConnectionRepositoryError> {
        Ok(self
            .transaction_existing(|file, store| {
                Ok(if change(file, store)? {
                    ExistingChange::Write(())
                } else {
                    ExistingChange::Reject
                })
            })?
            .is_some())
    }

    /// Read the exact retained descriptor under the existing repository
    /// sidecar. A write returns the descriptor from the successful atomic
    /// replacement itself, never a subsequent path lookup.
    /// Path recheck detects an observed replacement, not a compare-and-rename
    /// against writers that bypass the sidecar.
    #[cfg(unix)]
    pub(super) fn transaction_existing<T>(
        &self,
        change: impl FnOnce(
            &std::fs::File,
            &mut StoreFile,
        ) -> Result<ExistingChange<T>, ConnectionRepositoryError>,
    ) -> Result<Option<(T, Option<std::fs::File>)>, ConnectionRepositoryError> {
        use rustix::fs::{open, Mode, OFlags};
        use std::os::unix::fs::MetadataExt;

        let parent = self
            .path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let lock = match open(
            self.path.with_added_extension("lock"),
            OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        ) {
            Ok(fd) => std::fs::File::from(fd),
            Err(error) if error == rustix::io::Errno::NOENT => return Ok(None),
            Err(error) => return Err(io_error(error.into())),
        };
        if !lock.metadata().map_err(io_error)?.is_file() {
            return Ok(None);
        }
        lock.lock().map_err(io_error)?;
        let Some(file) = open_delete_store_file(&self.path)? else {
            return Ok(None);
        };
        let mut store = serde_json::from_reader(&file).map_err(|error| {
            ConnectionRepositoryError::BackendUnavailable(format!(
                "parse the connection store at line {}, column {}",
                error.line(),
                error.column()
            ))
        })?;
        let changed = change(&file, &mut store)?;
        if matches!(&changed, ExistingChange::Reject) {
            return Ok(None);
        }
        let original = file.metadata().map_err(io_error)?;
        let still_current = || {
            let Some(current) = open_delete_store_file(&self.path)? else {
                return Ok(false);
            };
            let current = current.metadata().map_err(io_error)?;
            Ok((current.dev(), current.ino()) == (original.dev(), original.ino()))
        };
        match changed {
            ExistingChange::Reject => Ok(None),
            ExistingChange::Keep(value) => Ok(still_current()?.then_some((value, None))),
            ExistingChange::Write(value) => Ok(self
                .persist_store(parent, &store, still_current)?
                .map(|committed| (value, Some(committed)))),
        }
    }
}

#[cfg(unix)]
pub(crate) fn open_delete_store_file(
    path: &Path,
) -> Result<Option<std::fs::File>, ConnectionRepositoryError> {
    use rustix::fs::{open, Mode, OFlags};
    use std::os::unix::fs::MetadataExt;
    let fd = match open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => fd,
        Err(error) if error == rustix::io::Errno::NOENT || error == rustix::io::Errno::LOOP => {
            return Ok(None);
        }
        Err(error) => return Err(io_error(error.into())),
    };
    let file = std::fs::File::from(fd);
    let metadata = file.metadata().map_err(io_error)?;
    if !metadata.is_file() || metadata.nlink() != 1 {
        return Ok(None);
    }
    Ok(Some(file))
}
