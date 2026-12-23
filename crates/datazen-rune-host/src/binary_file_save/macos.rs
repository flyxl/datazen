use rustix::fs::{
    fstat, mkdirat, openat, renameat_with, statat, unlinkat, AtFlags, Mode, OFlags, RenameFlags,
};

use super::{io, verify_directory, File, OsStr, Path, Write};

const STAGED_FILE: &str = "value";

struct Staging<'a> {
    parent: &'a File,
    name: String,
    directory: File,
}

impl Drop for Staging<'_> {
    fn drop(&mut self) {
        let _ = unlinkat(&self.directory, STAGED_FILE, AtFlags::empty());
        let original = fstat(&self.directory);
        let current = statat(self.parent, self.name.as_str(), AtFlags::SYMLINK_NOFOLLOW);
        if matches!((original, current), (Ok(left), Ok(right))
            if left.st_dev == right.st_dev && left.st_ino == right.st_ino)
        {
            let _ = unlinkat(self.parent, self.name.as_str(), AtFlags::REMOVEDIR);
        }
    }
}

pub(super) fn publish_in(
    parent_fd: &File,
    parent: &Path,
    leaf: &OsStr,
    bytes: &[u8],
) -> io::Result<()> {
    let directory_mode = Mode::RUSR | Mode::WUSR | Mode::XUSR;
    let name = format!(".datazen-value-{}", uuid::Uuid::new_v4());
    mkdirat(parent_fd, name.as_str(), directory_mode)?;
    let directory = File::from(openat(
        parent_fd,
        name.as_str(),
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?);
    let stage = Staging {
        parent: parent_fd,
        name,
        directory,
    };
    let metadata = fstat(&stage.directory)?;
    let current_uid = rustix::process::geteuid().as_raw();
    if metadata.st_uid != current_uid || Mode::from_raw_mode(metadata.st_mode) != directory_mode {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    verify_directory(&stage.directory, &parent.join(&stage.name))?;
    let mut value = File::from(openat(
        &stage.directory,
        STAGED_FILE,
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::RUSR | Mode::WUSR,
    )?);
    value.write_all(bytes)?;
    value.sync_all()?;
    verify_directory(parent_fd, parent)?;
    // Publish through both open directories, exclusively at the approved leaf.
    renameat_with(
        &stage.directory,
        STAGED_FILE,
        parent_fd,
        leaf,
        RenameFlags::NOREPLACE,
    )?;
    Ok(())
}
