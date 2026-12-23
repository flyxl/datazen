//! Dormant lock for future cooperating writers. It does not protect any
//! existing writer or authorize changing workflow or dashboard data.
use crate::startup_diagnostics_consent::ProfileAnchor;
use rustix::fs::{openat, Mode, OFlags};
use std::{
    fs::{File, TryLockError},
    os::unix::fs::MetadataExt,
    path::Path,
};

const LOCK: &str = "workflow-dashboard-mutation-v1.lock";
const FLAGS: OFlags = OFlags::RDWR
    .union(OFlags::NOFOLLOW)
    .union(OFlags::NONBLOCK)
    .union(OFlags::CLOEXEC);

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Error {
    Unavailable,
    Busy,
    Changed,
}

/// Keeps the flock and its rooted directory alive. Not recursive.
pub(super) struct Intent {
    root: File,
    lock: File,
}

fn open(root: &File, create: bool) -> Result<File, Error> {
    let flags = if create {
        FLAGS | OFlags::CREATE
    } else {
        FLAGS
    };
    let file = File::from(
        openat(root, LOCK, flags, Mode::RUSR | Mode::WUSR).map_err(|_| Error::Unavailable)?,
    );
    identity(&file)?;
    Ok(file)
}

fn identity(file: &File) -> Result<(u64, u64), Error> {
    let m = file.metadata().map_err(|_| Error::Unavailable)?;
    if !m.is_file()
        || m.nlink() != 1
        || m.uid() != rustix::process::geteuid().as_raw()
        || m.mode() & 0o7777 != 0o600
        || m.len() != 0
    {
        return Err(Error::Unavailable);
    }
    Ok((m.dev(), m.ino()))
}

impl Intent {
    pub(super) fn acquire(anchor: &ProfileAnchor, data_dir: &Path) -> Result<Self, Error> {
        if !anchor.app_root_matches(data_dir) {
            return Err(Error::Unavailable);
        }
        let root = anchor.try_clone_current_root().ok_or(Error::Unavailable)?;
        let token = Self::acquire_in_root(root)?;
        token.verify_current_for_commit(anchor, data_dir)?;
        Ok(token)
    }

    // Root must be an already verified profile anchor, or an owned,
    // disposable directory in a test. Never resolve a user path here.
    fn acquire_in_root(root: File) -> Result<Self, Error> {
        let lock = open(&root, true)?;
        lock.try_lock().map_err(|error| match error {
            TryLockError::WouldBlock => Error::Busy,
            _ => Error::Unavailable,
        })?;
        let token = Self { root, lock };
        token.check_entry()?;
        Ok(token)
    }

    /// Momentary identity check only. This does not coordinate legacy writers,
    /// authorize a commit, or prevent an uncooperative same-UID replacement.
    pub(super) fn verify_current_for_commit(
        &self,
        anchor: &ProfileAnchor,
        data_dir: &Path,
    ) -> Result<(), Error> {
        if !anchor.app_root_matches(data_dir) {
            return Err(Error::Changed);
        }
        let current = anchor.try_clone_current_root().ok_or(Error::Changed)?;
        let inode = |f: &File| {
            f.metadata()
                .map(|m| (m.dev(), m.ino()))
                .map_err(|_| Error::Changed)
        };
        if inode(&current)? != inode(&self.root)? {
            return Err(Error::Changed);
        }
        self.check_entry()
    }

    fn check_entry(&self) -> Result<(), Error> {
        let visible = open(&self.root, false).map_err(|_| Error::Changed)?;
        let held = identity(&self.lock).map_err(|_| Error::Changed)?;
        if identity(&visible).map_err(|_| Error::Changed)? != held {
            return Err(Error::Changed);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};

    #[test]
    fn same_root_contends_until_drop_other_root_does_not() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let first = Intent::acquire_in_root(File::open(a.path()).unwrap()).unwrap();
        assert!(matches!(
            Intent::acquire_in_root(File::open(a.path()).unwrap()),
            Err(Error::Busy)
        ));
        let _other = Intent::acquire_in_root(File::open(b.path()).unwrap()).unwrap();
        drop(first);
        let _next = Intent::acquire_in_root(File::open(a.path()).unwrap()).unwrap();
        assert_eq!(fs::read_dir(a.path()).unwrap().count(), 1);
    }

    #[test]
    fn replaced_and_symlink_sidecars_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(LOCK);
        let old = dir.path().join("old-lock");
        let first = Intent::acquire_in_root(File::open(dir.path()).unwrap()).unwrap();
        fs::rename(&path, &old).unwrap();
        symlink(&old, &path).unwrap();
        assert!(matches!(
            Intent::acquire_in_root(File::open(dir.path()).unwrap()),
            Err(Error::Unavailable)
        ));
        fs::remove_file(&path).unwrap();
        let _replacement = Intent::acquire_in_root(File::open(dir.path()).unwrap()).unwrap();
        assert_eq!(first.check_entry(), Err(Error::Changed));
    }
    #[test]
    fn existing_malformed_sidecar_is_neither_acquired_nor_changed() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(LOCK);
        fs::write(&path, b"").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(matches!(
            Intent::acquire_in_root(File::open(dir.path()).unwrap()),
            Err(Error::Unavailable)
        ));
        assert_eq!(fs::metadata(&path).unwrap().mode() & 0o7777, 0o644);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        fs::write(&path, b"unchanged").unwrap();
        assert!(matches!(
            Intent::acquire_in_root(File::open(dir.path()).unwrap()),
            Err(Error::Unavailable)
        ));
        assert_eq!(fs::read(&path).unwrap().as_slice(), b"unchanged");
    }
}
