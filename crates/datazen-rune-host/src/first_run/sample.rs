//! Stage and publish the bundled sample in a directory we own.
use super::super::fs::{create_directory, missing, verify_directory, StagedDirectory, StagedFile};
use datazen_driver_bundle::file as local_db;
use std::{
    ffi::OsStr,
    fs::File,
    io,
    path::{Path, PathBuf},
};

pub(in crate::onboarding_sample) const NAME: &str = "playground.db";

pub(in crate::onboarding_sample) fn database_path(root: &Path) -> PathBuf {
    root.join("sample").join(NAME)
}

pub(in crate::onboarding_sample) fn stage(parent: &StagedDirectory) -> io::Result<File> {
    let directory = create_directory(&parent.directory, OsStr::new("sample"))?;
    initialize(&directory, &parent.path.join("sample"))?;
    directory.sync_all()?;
    Ok(directory)
}

/// The directory descriptor must have been opened by the caller while acquiring
/// ownership of a fresh private staging directory. Refuse a moved directory,
/// symlink path, relative path, or any competing/preexisting artifact.
fn initialize(owned_dir: &File, absolute_dir: &Path) -> io::Result<PathBuf> {
    verify_directory(owned_dir, absolute_dir)?;
    let name = OsStr::new(NAME);
    if !missing(owned_dir, name)? {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "Sample already exists",
        ));
    }
    let staged = StagedFile::new(owned_dir)?;
    let file_path = absolute_dir.join(staged.name());
    staged.verify()?;
    local_db::seed_sample_file(&file_path)?;
    staged.file.sync_all()?;
    verify_directory(owned_dir, absolute_dir)?;
    staged.publish(name)?;
    Ok(absolute_dir.join(NAME))
}

#[cfg(test)]
#[path = "sample/tests.rs"]
mod tests;
