//! Atomic final publication for the shared Native navigator single/batch route.

use super::{publish, ExportError};
use std::io::{ErrorKind, Write};

#[test]
fn publishes_a_new_complete_file() {
    let root = tempfile::tempdir().unwrap();
    let mut staged = tempfile::NamedTempFile::new_in(root.path()).unwrap();
    staged.write_all(b"complete export").unwrap();
    let target = root.path().join("new.zip");
    let temporary = staged.path().to_owned();
    publish(staged, &target).unwrap();
    assert_eq!(std::fs::read(target).unwrap(), b"complete export");
    assert!(!temporary.exists());
}

#[test]
fn rejects_an_existing_file_without_altering_it_or_leaving_staging() {
    let root = tempfile::tempdir().unwrap();
    let target = root.path().join("occupied.zip");
    std::fs::write(&target, b"keep this file").unwrap();
    let mut staged = tempfile::NamedTempFile::new_in(root.path()).unwrap();
    staged.write_all(b"other complete export").unwrap();
    let temporary = staged.path().to_owned();
    assert!(matches!(
        publish(staged, &target),
        Err(ExportError::Io(error)) if error.kind() == ErrorKind::AlreadyExists
    ));
    assert_eq!(std::fs::read(target).unwrap(), b"keep this file");
    assert!(!temporary.exists());
}

#[test]
fn two_simultaneous_publications_never_replace_the_winner() {
    let root = tempfile::tempdir().unwrap();
    let target = root.path().join("race.zip");
    let mut first = tempfile::NamedTempFile::new_in(root.path()).unwrap();
    let mut second = tempfile::NamedTempFile::new_in(root.path()).unwrap();
    first.write_all(b"one complete export").unwrap();
    second.write_all(b"two complete export").unwrap();
    let barrier = std::sync::Barrier::new(2);
    let results = std::thread::scope(|scope| {
        let (target, barrier) = (&target, &barrier);
        let first = scope.spawn(move || {
            barrier.wait();
            (&b"one complete export"[..], publish(first, target))
        });
        let second = scope.spawn(move || {
            barrier.wait();
            (&b"two complete export"[..], publish(second, target))
        });
        [first.join().unwrap(), second.join().unwrap()]
    });
    let winner = results.iter().find(|(_, result)| result.is_ok()).unwrap().0;
    assert_eq!(
        results.iter().filter(|(_, result)| result.is_ok()).count(),
        1
    );
    assert_eq!(
        results
            .iter()
            .filter(|(_, result)| matches!(
                result, Err(ExportError::Io(error)) if error.kind() == ErrorKind::AlreadyExists
            ))
            .count(),
        1
    );
    assert_eq!(std::fs::read(target).unwrap().as_slice(), winner);
}

#[cfg(unix)]
#[test]
fn an_existing_symlink_cannot_redirect_or_replace_an_export() {
    let root = tempfile::tempdir().unwrap();
    let other = root.path().join("other.zip");
    let target = root.path().join("link.zip");
    std::fs::write(&other, b"other data").unwrap();
    std::os::unix::fs::symlink(&other, &target).unwrap();
    let mut staged = tempfile::NamedTempFile::new_in(root.path()).unwrap();
    staged.write_all(b"new data").unwrap();
    assert!(matches!(
        publish(staged, &target),
        Err(ExportError::Io(error)) if error.kind() == ErrorKind::AlreadyExists
    ));
    assert!(std::fs::symlink_metadata(&target)
        .unwrap()
        .file_type()
        .is_symlink());
    assert_eq!(std::fs::read(other).unwrap(), b"other data");
}
