use super::*;
use std::{fs, os::unix::fs::DirBuilderExt};

#[test]
fn draft_cancel_restart_replacement_and_revocation() {
    let tmp = tempfile::tempdir().unwrap();
    let profile = File::open(tmp.path()).unwrap();
    let a = tmp.path().join("a");
    let b = tmp.path().join("b");
    for p in [&a, &b] {
        fs::DirBuilder::new().mode(0o700).create(p).unwrap();
    }
    let sa = SelectedDirectory::capture(a.clone()).unwrap();
    assert!(acquire_at(&profile, metadata_witness).unwrap().is_none());
    approve_at(&profile, &sa, metadata_witness).unwrap();
    {
        let _draft = SelectedDirectory::capture(b.clone()).unwrap();
    }
    let new_process_root = File::open(tmp.path()).unwrap();
    let original = acquire_at(&new_process_root, metadata_witness)
        .unwrap()
        .unwrap();
    assert_eq!(
        original.metadata().unwrap().ino(),
        a.metadata().unwrap().ino()
    );
    assert!(!tmp.path().join("settings.json").exists());
    let sb = SelectedDirectory::capture(b.clone()).unwrap();
    approve_at(&profile, &sb, metadata_witness).unwrap();
    fs::rename(&b, b.with_extension("old")).unwrap();
    fs::DirBuilder::new().mode(0o700).create(&b).unwrap();
    assert!(matches!(
        acquire_at(&new_process_root, metadata_witness),
        Err(ApprovalError::Reselect)
    ));
    revoke_at(&profile).unwrap();
    assert!(acquire_at(&new_process_root, metadata_witness)
        .unwrap()
        .is_none());
}
