//! Private-generation publication for an explicitly accepted first-run sample.
//! An existing profile (even an empty directory) is never taken over.
use super::fs::{
    changed, create_directory, missing, verify_directory, StagedDirectory, StagedFile,
};
use std::{
    ffi::OsStr,
    fs::File,
    io::{self, Write},
    path::Path,
};

#[path = "sample.rs"]
pub(super) mod sample;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Publication {
    Committed,
    CommittedParentSyncFailed,
}

/// The caller pins the canonical immediate parent after first-run admission.
/// The callback must persist exactly one password-free SQLite profile using the
/// real Native repository. Its database path is the final absolute path.
/// No live adapter may run against staging or the destination before publication.
pub(super) fn publish(
    parent: &File,
    root: &Path,
    version: i32,
    make_sample: bool,
    save_connection: impl FnOnce(&Path, &Path) -> io::Result<()>,
    revalidate: impl FnOnce() -> io::Result<()>,
) -> io::Result<Publication> {
    publish_with(
        parent,
        root,
        version,
        make_sample,
        |store, db| save_connection(store, db).map(|()| true),
        |_| Ok(()),
        revalidate,
    )
}

pub(super) fn publish_with(
    parent: &File,
    root: &Path,
    version: i32,
    make_sample: bool,
    save_connection: impl FnOnce(&Path, &Path) -> io::Result<bool>,
    decorate: impl FnOnce(&StagedDirectory) -> io::Result<()>,
    revalidate: impl FnOnce() -> io::Result<()>,
) -> io::Result<Publication> {
    let parent_path = root.parent().ok_or_else(changed)?;
    let leaf = root.file_name().ok_or_else(changed)?;
    verify_directory(parent, parent_path)?;
    if !missing(parent, leaf)? {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    let stage = StagedDirectory::new(parent, parent_path)?;
    stage.verify()?;
    if make_sample {
        let sample_handle = create_directory(&stage.directory, OsStr::new("sample"))?;
        sample::initialize(&sample_handle, &stage.path.join("sample"))?;
        sample_handle.sync_all()?;
    }
    stage.verify()?;
    let connections = stage.path.join("connections.json");
    let has_connection = save_connection(&connections, &root.join("sample/playground.db"))?;
    stage.verify()?;
    if has_connection {
        File::open(connections)?.sync_all()?;
    }
    decorate(&stage)?;
    finish(&stage, parent, root, version, revalidate)
}

pub(super) fn finish(
    stage: &StagedDirectory,
    parent: &File,
    root: &Path,
    version: i32,
    revalidate: impl FnOnce() -> io::Result<()>,
) -> io::Result<Publication> {
    let parent_path = root.parent().ok_or_else(changed)?;
    let leaf = root.file_name().ok_or_else(changed)?;
    verify_directory(parent, parent_path)?;
    if !missing(parent, leaf)? {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    stage.verify()?;
    let mut settings = StagedFile::new(&stage.directory)?;
    serde_json::to_writer(
        &mut settings.file,
        &serde_json::json!({"onboarding":{"completed":true,"version":version}}),
    )?;
    settings.file.flush()?;
    settings.file.sync_all()?;
    settings.publish(OsStr::new("settings.json"))?;
    stage.directory.sync_all()?;
    revalidate()?;
    verify_directory(parent, parent_path)?;
    stage.publish(leaf)?;
    Ok(if parent.sync_all().is_ok() {
        Publication::Committed
    } else {
        Publication::CommittedParentSyncFailed
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn callback_failure_and_destination_race_do_not_publish() {
        let dir = tempfile::tempdir().unwrap();
        let canonical = dir.path().canonicalize().unwrap();
        let parent = File::open(&canonical).unwrap();
        let root = canonical.join("profile");
        assert!(publish(
            &parent,
            &root,
            1,
            true,
            |_, _| Err(io::Error::other("fixture refuses save")),
            || Ok(())
        )
        .is_err());
        assert!(fs::read_dir(dir.path()).unwrap().next().is_none());
        assert!(publish(
            &parent,
            &root,
            1,
            true,
            |stage, _| {
                fs::write(stage, b"fixture")?;
                fs::create_dir(&root)?;
                fs::write(root.join("sentinel"), b"original")
            },
            || Ok(())
        )
        .is_err());
        assert_eq!(fs::read(root.join("sentinel")).unwrap(), b"original");
        assert!(!root.join("settings.json").exists());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn explicit_publication_exposes_only_a_complete_generation() {
        let dir = tempfile::tempdir().unwrap();
        let canonical = dir.path().canonicalize().unwrap();
        let parent = File::open(&canonical).unwrap();
        let root = canonical.join("profile");
        assert_eq!(
            publish(
                &parent,
                &root,
                1,
                true,
                |stage, final_db| {
                    assert!(!root.exists());
                    assert_eq!(final_db, root.join("sample/playground.db"));
                    fs::write(stage, b"fixture")
                },
                || Ok(())
            )
            .unwrap(),
            Publication::Committed
        );
        assert!(root.join("sample/playground.db").is_file());
        assert_eq!(fs::read(root.join("connections.json")).unwrap(), b"fixture");
        let settings: serde_json::Value =
            serde_json::from_slice(&fs::read(root.join("settings.json")).unwrap()).unwrap();
        assert_eq!(
            settings["onboarding"],
            serde_json::json!({"completed":true,"version":1})
        );
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
