use super::*;
use std::fs;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};

#[test]
fn unsupported_and_malformed_receipts_fail_closed() {
    assert!(supports_filesystem(0xef53));
    assert!(!supports_filesystem(0x794c7630)); // overlay
    assert!(!supports_filesystem(0x65735546)); // FUSE
    assert!(!supports_filesystem(0x6969)); // NFS
    let tmp = tempfile::tempdir().unwrap();
    let profile = File::open(tmp.path()).unwrap();
    let path = tmp.path().join("candidate");
    fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
    let selection = SelectedDirectory::capture(path).unwrap();
    assert!(matches!(
        approve_at(&profile, &selection, |_| None),
        Err(ApprovalError::Reselect)
    ));
    assert!(!tmp.path().join(PRIVATE).exists());
    approve_at(&profile, &selection, metadata_witness).unwrap();
    let receipt = tmp.path().join(PRIVATE).join(RECORD);
    fs::set_permissions(&receipt, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(matches!(
        acquire_at(&profile, metadata_witness),
        Err(ApprovalError::Reselect)
    ));
    fs::set_permissions(&receipt, fs::Permissions::from_mode(0o600)).unwrap();
    fs::write(receipt, b"DZC1truncated").unwrap();
    assert!(matches!(
        acquire_at(&profile, metadata_witness),
        Err(ApprovalError::Reselect)
    ));
}
