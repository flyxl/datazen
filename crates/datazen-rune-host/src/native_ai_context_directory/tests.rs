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
