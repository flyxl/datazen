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
