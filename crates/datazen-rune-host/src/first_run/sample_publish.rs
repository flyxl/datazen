//! Private-generation publication for an explicitly accepted first-run sample.
//! An existing profile (even an empty directory) is never taken over.
use super::fs::{changed, missing, verify_directory, StagedDirectory, StagedFile};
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
/// The callback must persist exactly one password-free file profile using the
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
        sample::stage(&stage)?;
    }
    stage.verify()?;
    let connections = stage.path.join("connections.json");
    let has_connection = save_connection(&connections, &sample::database_path(root))?;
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
#[path = "sample_publish/tests.rs"]
mod tests;
