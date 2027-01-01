//! Linux fixed-leaf preparation for an explicit Context directory action.
//! No mount-time call, path supplied by UI, directory enumeration, or OS launch.
use std::{fs::File, os::unix::fs::MetadataExt};

use rustix::fs::{mkdirat, openat, Mode, OFlags};
use rustix::io::Errno;

use crate::startup_diagnostics_consent::ProfileAnchor;

const LEAF: &str = "context";
const PRIVATE: Mode = Mode::RUSR.union(Mode::WUSR).union(Mode::XUSR);
const DIR_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

pub(crate) fn prepare_for_explicit_open(profile: &ProfileAnchor) -> Option<File> {
    let root = profile.try_clone_current_root()?;
    let directory = prepare_at_verified_root(&root)?;
    // Retire the request if the eligible profile changed while preparing.
    profile.try_clone_current_root()?;
    Some(directory)
}

fn prepare_at_verified_root(root: &File) -> Option<File> {
    match mkdirat(root, LEAF, PRIVATE) {
        Ok(()) | Err(Errno::EXIST) => {}
        Err(_) => return None,
    }
    let directory = File::from(openat(root, LEAF, DIR_FLAGS, Mode::empty()).ok()?);
    let meta = directory.metadata().ok()?;
    (meta.is_dir()
        && meta.uid() == rustix::process::geteuid().as_raw()
        && meta.mode() & 0o7777 == 0o700
        && meta.dev() == root.metadata().ok()?.dev())
    .then_some(directory)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod anchor_tests;
