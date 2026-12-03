//! Private-generation publication for an explicitly accepted first-run sample.
//! An existing profile (even an empty directory) is never taken over.
use rustix::fs::{renameat_with, RenameFlags};
use std::{fs::{self, File}, io::{self, Write}, os::{fd::AsRawFd, unix::fs::MetadataExt}, path::Path};

#[path = "sample.rs"]
mod sample;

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
    let failed = || io::Error::other("Onboarding profile destination changed");
    let parent_path = root.parent().ok_or_else(failed)?;
    let leaf = root.file_name().ok_or_else(failed)?;
    let expected = parent.metadata()?;
    let verify = || -> io::Result<()> {
        if !root.is_absolute() || !expected.is_dir() || fs::canonicalize(parent_path)? != parent_path {
            return Err(failed());
        }
        let observed = fs::symlink_metadata(parent_path)?;
        if !observed.is_dir() || (expected.dev(), expected.ino()) != (observed.dev(), observed.ino()) {
            return Err(failed());
        }
        Ok(())
    };
    verify()?;
    let pinned = std::path::PathBuf::from(format!("/proc/self/fd/{}", parent.as_raw_fd()));
    match fs::symlink_metadata(pinned.join(leaf)) {
        Ok(_) => return Err(io::ErrorKind::AlreadyExists.into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let stage = tempfile::Builder::new().prefix(".datazen-onboarding-").tempdir_in(&pinned)?;
    let canonical_stage = fs::canonicalize(stage.path())?;
    if canonical_stage.parent() != Some(parent_path) { return Err(failed()); }
    let sample_dir = canonical_stage.join("sample");
    if make_sample {
        fs::create_dir(&sample_dir)?;
        let sample_handle = File::open(&sample_dir)?;
        sample::initialize(&sample_handle, &sample_dir)?;
        sample_handle.sync_all()?;
    }
    save_connection(&canonical_stage.join("connections.json"), &root.join("sample/playground.db"))?;
    File::open(canonical_stage.join("connections.json"))?.sync_all()?;
    let mut settings = File::create_new(canonical_stage.join("settings.json"))?;
    serde_json::to_writer(&mut settings, &serde_json::json!({"onboarding":{"completed":true,"version":version}}))?;
    settings.flush()?;
    settings.sync_all()?;
    File::open(&canonical_stage)?.sync_all()?;
    revalidate()?;
    verify()?;
    renameat_with(parent, stage.path().file_name().ok_or_else(failed)?, parent, leaf, RenameFlags::NOREPLACE)?;
    // The old private name is now absent. Suppress TempDir cleanup so that
    // it cannot remove a different process's future reuse of that name.
    let _ = stage.keep();
    Ok(if parent.sync_all().is_ok() { Publication::Committed } else { Publication::CommittedParentSyncFailed })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn callback_failure_and_destination_race_do_not_publish() {
        let dir=tempfile::tempdir().unwrap();
        let parent=File::open(dir.path()).unwrap();
        let root=dir.path().join("profile");
        assert!(publish(&parent,&root,1,true,|_,_| Err(io::Error::other("fixture refuses save")),|| Ok(())).is_err());
        assert!(fs::read_dir(dir.path()).unwrap().next().is_none());
        assert!(publish(&parent,&root,1,true,|stage,_| {
            fs::write(stage,b"fixture")?;
            fs::create_dir(&root)?;
            fs::write(root.join("sentinel"),b"original")
        }, || Ok(())).is_err());
        assert_eq!(fs::read(root.join("sentinel")).unwrap(),b"original");
        assert!(!root.join("settings.json").exists());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(),1);
    }

    #[test]
    fn explicit_publication_exposes_only_a_complete_generation() {
        let dir=tempfile::tempdir().unwrap();
        let parent=File::open(dir.path()).unwrap();
        let root=dir.path().join("profile");
        assert_eq!(publish(&parent,&root,1,true,|stage,final_db| {
            assert!(!root.exists());
            assert_eq!(final_db,root.join("sample/playground.db"));
            fs::write(stage,b"fixture")
        }, || Ok(())).unwrap(),Publication::Committed);
        assert!(root.join("sample/playground.db").is_file());
        assert_eq!(fs::read(root.join("connections.json")).unwrap(),b"fixture");
        let settings:serde_json::Value=serde_json::from_slice(&fs::read(root.join("settings.json")).unwrap()).unwrap();
        assert_eq!(settings["onboarding"],serde_json::json!({"completed":true,"version":1}));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(),1);
    }
}
