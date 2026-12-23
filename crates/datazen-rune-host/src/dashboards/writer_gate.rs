//! One short-lived commit gate shared by the Native dashboard publishers.
//! A lock cannot coordinate old external writers; every publisher must also
//! compare its own disk revision before replacing any document.
use std::{fs::File, io, path::Path};

pub(super) struct Gate {
    #[cfg(target_os = "linux")]
    root: File,
    #[cfg(target_os = "linux")]
    lock: File,
}

#[cfg(target_os = "linux")]
const NAME: &str = ".datazen-dashboard-writer-v1.lock";

#[cfg(target_os = "linux")]
fn identity(file: &File, directory: bool) -> io::Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata()?;
    let owned = meta.uid() == rustix::process::geteuid().as_raw();
    let valid = if directory {
        meta.is_dir() && meta.mode() & 0o022 == 0
    } else {
        meta.is_file() && meta.nlink() == 1 && meta.len() == 0 && meta.mode() & 0o7777 == 0o600
    };
    if !(valid && owned) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "unsafe dashboard writer lock",
        ));
    }
    Ok((meta.dev(), meta.ino()))
}

#[cfg(target_os = "linux")]
fn parent(path: &Path) -> io::Result<File> {
    use rustix::fs::{open, Mode, OFlags};
    let path = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let fd = open(
        path,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    let file = File::from(fd);
    identity(&file, true)?;
    Ok(file)
}

#[cfg(target_os = "linux")]
fn lock_at(root: &File, create: bool) -> io::Result<File> {
    use rustix::fs::{openat, Mode, OFlags};
    let mut flags = OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
    if create {
        flags |= OFlags::CREATE;
    }
    let file = File::from(openat(root, NAME, flags, Mode::RUSR | Mode::WUSR)?);
    identity(&file, false)?;
    Ok(file)
}

impl Gate {
    pub(super) fn acquire(path: &Path) -> io::Result<Self> {
        #[cfg(target_os = "linux")]
        {
            let root = parent(path)?;
            let lock = lock_at(&root, true)?;
            lock.try_lock().map_err(|err| match err {
                std::fs::TryLockError::WouldBlock => io::Error::from(io::ErrorKind::WouldBlock),
                std::fs::TryLockError::Error(err) => err,
            })?;
            let gate = Self { root, lock };
            gate.verify(path)?;
            Ok(gate)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = path;
            Ok(Self {})
        }
    }

    pub(super) fn verify(&self, path: &Path) -> io::Result<()> {
        #[cfg(target_os = "linux")]
        {
            let current = parent(path)?;
            if identity(&current, true)? != identity(&self.root, true)?
                || identity(&lock_at(&current, false)?, false)? != identity(&self.lock, false)?
            {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    "dashboard writer lock changed",
                ));
            }
        }
        #[cfg(not(target_os = "linux"))]
        let _ = path;
        Ok(())
    }
}
