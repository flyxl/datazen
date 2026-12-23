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
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    #[test]
    fn creates_one_private_fixed_leaf_and_reopens_same_inode() {
        let profile = tempfile::tempdir().unwrap();
        let root = File::open(profile.path()).unwrap();
        assert!(!profile.path().join(LEAF).exists());
        let opened = prepare_at_verified_root(&root).unwrap().metadata().unwrap();
        assert_eq!(opened.mode() & 0o7777, 0o700);
        assert_eq!(std::fs::read_dir(profile.path()).unwrap().count(), 1);
        let reopened = prepare_at_verified_root(&root).unwrap().metadata().unwrap();
        assert_eq!(
            (opened.dev(), opened.ino()),
            (reopened.dev(), reopened.ino())
        );
    }

    #[test]
    fn refuses_symlink_regular_file_and_preexisting_broad_permissions() {
        let profile = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let root = File::open(profile.path()).unwrap();
        let leaf = profile.path().join(LEAF);
        symlink(outside.path(), &leaf).unwrap();
        assert!(prepare_at_verified_root(&root).is_none());
        assert!(leaf.symlink_metadata().unwrap().is_symlink());
        assert_eq!(std::fs::read_dir(outside.path()).unwrap().count(), 0);
        std::fs::remove_file(&leaf).unwrap();
        std::fs::write(&leaf, b"keep").unwrap();
        assert!(prepare_at_verified_root(&root).is_none());
        assert_eq!(std::fs::read(&leaf).unwrap(), b"keep");
        std::fs::remove_file(&leaf).unwrap();
        std::fs::create_dir(&leaf).unwrap();
        std::fs::set_permissions(&leaf, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(prepare_at_verified_root(&root).is_none());
        assert_eq!(leaf.metadata().unwrap().mode() & 0o7777, 0o755);
    }
}

#[cfg(test)]
mod anchor_tests {
    use super::*;
    use crate::startup_diagnostics_consent::DefaultProfile;
    use std::{fs, os::unix::fs::PermissionsExt};

    #[test]
    fn refuses_a_replaced_store_without_preparing_context() {
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch
            .path()
            .canonicalize()
            .unwrap()
            .join("datazen-native");
        fs::create_dir(&root).unwrap();
        let store = root.join("connections.json");
        let write_store = |p: &std::path::Path| {
            fs::write(p, br#"{"connections":[]}"#).unwrap();
            fs::set_permissions(p, fs::Permissions::from_mode(0o600)).unwrap();
        };
        write_store(&store);
        let anchor = ProfileAnchor::capture(DefaultProfile {
            connections: &store,
            override_present: false,
            xdg_data_home: root.parent().map(std::path::Path::as_os_str),
            home: None,
        })
        .unwrap();
        let replacement = root.join("new.json");
        write_store(&replacement);
        fs::rename(&replacement, &store).unwrap();
        assert!(prepare_for_explicit_open(&anchor).is_none());
        assert!(!root.join(LEAF).exists());
    }
}
