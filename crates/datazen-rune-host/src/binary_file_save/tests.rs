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
