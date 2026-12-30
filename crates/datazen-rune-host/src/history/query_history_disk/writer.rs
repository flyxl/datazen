//! Hold the history sidecar for exactly the lifetime of one transaction.
use super::{err, Result, BUSY, DISK, IO, STALE};
use rustix::fs::{openat, Mode, OFlags};
use std::{
    fs::{File, TryLockError},
    os::unix::fs::MetadataExt,
    path::Path,
};

pub(super) struct Writer(File);

impl Drop for Writer {
    fn drop(&mut self) {
        // Closing one descriptor need not release a lock while a duplicate
        // still exists, e.g. between a concurrent fork and exec.
        if self.0.unlock().is_err() {
            tracing::warn!("Could not explicitly release the query history lock");
        }
    }
}

pub(super) fn lock(dir: &File, name: &Path) -> Result<Writer> {
    let sidecar = name.with_added_extension("lock");
    let lock = File::from(
        openat(
            dir,
            &sidecar,
            OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )
        .map_err(|_| err(IO))?,
    );
    let m = DISK.metadata(&lock)?;
    if !m.is_file()
        || m.nlink() != 1
        || m.mode() & 0o077 != 0
        || m.uid() != DISK.metadata(dir)?.uid()
    {
        return Err(err(IO));
    }
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Err(err(BUSY)),
        Err(_) => return Err(err(IO)),
    }
    let lock = Writer(lock);
    let current = DISK.child(dir, &sidecar)?.ok_or_else(|| err(STALE))?;
    let seen = DISK.metadata(&current)?;
    if (m.dev(), m.ino()) != (seen.dev(), seen.ino()) {
        return Err(err(STALE));
    }
    Ok(lock)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_descriptor_does_not_extend_the_transaction() {
        let root = tempfile::tempdir().unwrap();
        let dir = File::open(root.path()).unwrap();
        let name = Path::new("query-history.json");
        let writer = lock(&dir, name).unwrap();
        let duplicate = writer.0.try_clone().unwrap();
        assert!(matches!(lock(&dir, name), Err(e) if e.message == BUSY));

        drop(writer);
        let next = lock(&dir, name).unwrap();
        drop(duplicate);
        assert!(matches!(lock(&dir, name), Err(e) if e.message == BUSY));
        drop(next);
        assert!(lock(&dir, name).is_ok());
    }
}
