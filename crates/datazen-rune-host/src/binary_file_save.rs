//! One explicitly selected destination with atomic no-clobber publication.
use datazen_ui_api::{
    is_owned_binary_picker_destination, NativeBinaryFileSaveOutcome as Outcome,
    NATIVE_BINARY_PREVIEW_CELL_BYTES,
};
use rustix::fs::{open, openat, Mode, OFlags};
use std::{
    ffi::OsStr,
    fs::File,
    io::{self, Write},
    path::{Component, Path, PathBuf},
    sync::mpsc::{self, Receiver},
};

#[cfg(target_os = "macos")]
mod macos;

pub(crate) fn start(destination: PathBuf, bytes: Vec<u8>) -> io::Result<Receiver<Outcome>> {
    if !is_owned_binary_picker_destination(&destination)
        || bytes.len() > NATIVE_BINARY_PREVIEW_CELL_BYTES
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let (send, receive) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("r39-binary-file-save".into())
        .spawn(move || {
            let outcome = publish(&destination, &bytes).unwrap_or(Outcome::NotPublished);
            let _ = send.send(outcome);
        })?;
    Ok(receive)
}

#[cfg(target_os = "linux")]
fn fd_path(file: &File) -> PathBuf {
    use std::os::fd::AsRawFd;
    PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

#[cfg(target_os = "linux")]
fn verify_directory(file: &File, expected: &Path) -> io::Result<()> {
    if std::fs::read_link(fd_path(file))? == expected {
        Ok(())
    } else {
        Err(io::ErrorKind::InvalidInput.into())
    }
}

#[cfg(target_os = "macos")]
fn verify_directory(file: &File, expected: &Path) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let path = rustix::fs::getpath(file)?;
    if path.as_bytes() == expected.as_os_str().as_bytes() {
        Ok(())
    } else {
        Err(io::ErrorKind::InvalidInput.into())
    }
}

fn publish(path: &Path, bytes: &[u8]) -> io::Result<Outcome> {
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let leaf = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let mut fd = open("/", flags, Mode::empty())?;
    for part in parent.components() {
        match part {
            Component::RootDir => {}
            Component::Normal(name) => fd = openat(&fd, name, flags, Mode::empty())?,
            _ => return Err(io::ErrorKind::InvalidInput.into()),
        }
    }
    let parent_fd = File::from(fd);
    verify_directory(&parent_fd, parent)?;
    publish_in(&parent_fd, parent, leaf, bytes)?;
    Ok(if parent_fd.sync_all().is_ok() {
        Outcome::Saved
    } else {
        Outcome::PublishedDurabilityUnknown
    })
}

#[cfg(target_os = "linux")]
fn publish_in(parent_fd: &File, parent: &Path, leaf: &OsStr, bytes: &[u8]) -> io::Result<()> {
    use rustix::fs::{linkat, AtFlags, CWD};

    // O_TMPFILE never exposes a partially-written name. No named-temp
    // fallback, no racy cleanup and no filesystem type assumption.
    let mut file = File::from(openat(
        parent_fd,
        ".",
        OFlags::WRONLY | OFlags::TMPFILE | OFlags::CLOEXEC,
        Mode::RUSR | Mode::WUSR,
    )?);
    file.write_all(bytes)?;
    file.sync_all()?;
    verify_directory(parent_fd, parent)?;
    // Publish into the same verified directory inode; a concurrent rename
    // after validation could move that inode, never redirect us to a
    // replacement at the old path. Atomic no-clobber applies to its leaf.
    linkat(
        CWD,
        fd_path(&file),
        parent_fd,
        leaf,
        AtFlags::SYMLINK_FOLLOW,
    )?;
    Ok(())
}

#[cfg(target_os = "macos")]
use macos::publish_in;

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;

    // Run only in a deliberately admitted synthetic temp filesystem with
    // O_TMPFILE support. Unsupported mounts fail closed in production.
    #[test]
    fn publishes_exact_bytes_without_clobber_and_refuses_aliased_parent() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().canonicalize().unwrap();
        let blocked = directory.join("retained.bin");
        fs::write(&blocked, b"retained").unwrap();
        assert!(publish(&blocked, b"must-not-replace").is_err());
        assert_eq!(fs::read(&blocked).unwrap(), b"retained");

        let alias = directory.join("alias");
        symlink(&directory, &alias).unwrap();
        assert!(publish(&alias.join("refused.bin"), b"refused").is_err());
        assert!(!directory.join("refused.bin").exists());

        let chosen = directory.join("chosen.bin");
        let exact = [0, 0x7f, 0xff, 0x80, 0x20];
        assert_eq!(publish(&chosen, &exact).unwrap(), Outcome::Saved);
        assert_eq!(fs::read(&chosen).unwrap(), exact);
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 3);
    }
}
