use std::{
    fs::{self, File},
    io,
    path::Path,
};

use datazen_ui_api::native_app_archive::Failure;

use super::{
    checked_metadata,
    format::{self, Manifest, OWNED_ROOTS},
    io_failure, PENDING,
};

const NEW: &str = "new";
const OLD: &str = "old";
const INSTALLING: &str = "installing";
const COMMITTED: &str = "committed";

pub(super) fn queue(root: &Path, source: &Path) -> Result<(), Failure> {
    let pending = root.join(PENDING);
    if checked_metadata(root, Path::new(PENDING))
        .map_err(io_failure)?
        .is_some()
    {
        return Err(Failure::Unavailable);
    }

    let scratch = tempfile::tempdir_in(root).map_err(io_failure)?;
    let stage = scratch.path().join(NEW);
    format::read_into(source, &stage)?;
    format::validate(root, &stage)?;
    sync_tree(&stage).map_err(io_failure)?;
    fs::create_dir(scratch.path().join(OLD)).map_err(io_failure)?;
    sync_dir(scratch.path()).map_err(io_failure)?;
    fs::rename(scratch.path(), &pending).map_err(io_failure)?;
    if let Err(error) = sync_dir(root) {
        // If the publication failed, withdraw the queue before reporting an
        // error. If the rename already became durable and cannot be reversed,
        // the visible transaction is the one the user confirmed.
        if fs::rename(&pending, scratch.path()).is_ok() {
            return Err(io_failure(error));
        }
    }
    Ok(())
}

pub(super) fn pending(root: &Path) -> io::Result<Option<Result<(), Failure>>> {
    let dir = root.join(PENDING);
    let Some(metadata) = checked_metadata(root, Path::new(PENDING))? else {
        return Ok(None);
    };
    if !metadata.is_dir() {
        return Err(io::Error::other("profile restore transaction is invalid"));
    }

    if dir.join(COMMITTED).is_file() {
        retire(root, &dir)?;
        return Ok(Some(Ok(())));
    }
    let stage = dir.join(NEW);
    if dir.join(INSTALLING).is_file() {
        let manifest = format::manifest(&stage)
            .map_err(|_| io::Error::other("profile restore manifest is invalid"))?;
        rollback(root, &dir, &manifest)?;
        retire(root, &dir)?;
        return Ok(Some(Err(Failure::Unavailable)));
    }
    let manifest = match format::validate(root, &stage) {
        Ok(manifest) => manifest,
        Err(error) => {
            retire(root, &dir)?;
            return Ok(Some(Err(error)));
        }
    };
    if OWNED_ROOTS
        .iter()
        .any(|name| checked_metadata(root, Path::new(name)).is_err())
    {
        retire(root, &dir)?;
        return Ok(Some(Err(Failure::Unavailable)));
    }

    if detach_transfer_recovery(&stage).is_err() {
        retire(root, &dir)?;
        return Ok(Some(Err(Failure::Unavailable)));
    }
    marker(&dir, INSTALLING)?;
    if install(root, &dir, &manifest).is_err() {
        rollback(root, &dir, &manifest)?;
        retire(root, &dir)?;
        return Ok(Some(Err(Failure::Unavailable)));
    }
    marker(&dir, COMMITTED)?;
    retire(root, &dir)?;
    Ok(Some(Ok(())))
}

fn detach_transfer_recovery(stage: &Path) -> io::Result<()> {
    let path = stage.join("migration-runs.json");
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let Ok(mut runs) = serde_json::from_slice::<Vec<serde_json::Value>>(&bytes) else {
        return Ok(());
    };
    let mut changed = false;
    // An archive can predate later commits or a successful recovery. Its
    // history remains readable but cannot authorize another write.
    for run in &mut runs {
        if let Some(scope) = run
            .get_mut("transferRecoveryScope")
            .and_then(serde_json::Value::as_object_mut)
        {
            for key in ["insertPlan", "writerEpoch", "journalsAllCommits"] {
                changed |= scope.remove(key).is_some();
            }
        }
    }
    if changed {
        let mut staged = tempfile::NamedTempFile::new_in(stage)?;
        serde_json::to_writer(staged.as_file_mut(), &runs)?;
        staged.as_file().sync_all()?;
        staged.persist(path).map_err(|error| error.error)?;
        sync_dir(stage)?;
    }
    Ok(())
}

fn marker(dir: &Path, name: &str) -> io::Result<()> {
    File::create_new(dir.join(name))?.sync_all()?;
    sync_dir(dir)
}

fn install(root: &Path, dir: &Path, manifest: &Manifest) -> io::Result<()> {
    for name in OWNED_ROOTS {
        let destination = root.join(name);
        let backup = dir.join(OLD).join(name);
        if checked_metadata(root, Path::new(name))?.is_some() {
            ensure_parent(&backup)?;
            move_entry(&destination, &backup)?;
        }
        if manifest.roots.contains(*name) {
            ensure_parent(&destination)?;
            move_entry(&dir.join(NEW).join(name), &destination)?;
        }
    }
    sync_dir(root)
}

fn rollback(root: &Path, dir: &Path, manifest: &Manifest) -> io::Result<()> {
    for name in OWNED_ROOTS.iter().rev() {
        let destination = root.join(name);
        let staged = dir.join(NEW).join(name);
        let backup = dir.join(OLD).join(name);
        if manifest.roots.contains(*name)
            && checked_metadata(&dir.join(NEW), Path::new(name))?.is_none()
        {
            // The only operation that removes a staged entry is installing it.
            ensure_parent(&staged)?;
            move_entry(&destination, &staged)?;
        }
        if checked_metadata(&dir.join(OLD), Path::new(name))?.is_some() {
            ensure_parent(&destination)?;
            move_entry(&backup, &destination)?;
        }
    }
    sync_dir(root)
}

fn ensure_parent(path: &Path) -> io::Result<()> {
    let parent = parent(path)?;
    fs::create_dir_all(parent)?;
    if let Some(above) = parent.parent() {
        sync_dir(above)?;
    }
    Ok(())
}

fn move_entry(source: &Path, destination: &Path) -> io::Result<()> {
    fs::rename(source, destination)?;
    sync_dir(parent(source)?)?;
    sync_dir(parent(destination)?)
}

fn retire(root: &Path, dir: &Path) -> io::Result<()> {
    // Publish completion or rollback before removing any journal contents.
    // The garbage allocation has a private random name and is safe to leave
    // behind if a crash interrupts cleanup.
    let garbage = tempfile::tempdir_in(root)?;
    fs::rename(dir, garbage.path().join("retired"))?;
    sync_dir(root)
}

fn parent(path: &Path) -> io::Result<&Path> {
    path.parent()
        .ok_or_else(|| io::Error::other("profile path has no parent"))
}

fn sync_tree(path: &Path) -> io::Result<()> {
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            sync_tree(&entry.path())?;
        } else {
            File::open(entry.path())?.sync_all()?;
        }
    }
    sync_dir(path)
}

#[cfg(unix)]
fn sync_dir(path: &Path) -> io::Result<()> {
    File::open(path)?.sync_all()
}

#[cfg(not(unix))]
fn sync_dir(_: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::{write::SimpleFileOptions, ZipWriter};

    fn roots() -> (tempfile::TempDir, tempfile::TempDir, tempfile::TempDir) {
        let source = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(
            source.path().join("settings.json"),
            r#"{"ui":{"language":"en"}}"#,
        )
        .unwrap();
        fs::write(
            target.path().join("settings.json"),
            r#"{"ui":{"language":"zh-CN"}}"#,
        )
        .unwrap();
        (source, target, outside)
    }

    #[test]
    fn export_and_deferred_restore_preserve_external_database_and_keys() {
        let (source, target, outside) = roots();
        fs::write(source.path().join(".key"), b"source-secret-key").unwrap();
        fs::write(source.path().join("personal.sqlite"), b"external database").unwrap();
        fs::write(target.path().join("personal.sqlite"), b"local database").unwrap();
        fs::write(target.path().join(".key"), b"local-secret-key").unwrap();
        fs::write(
            source.path().join("migration-runs.json"),
            br#"
            [{"id":"transfer","outcome":"pending","transferRecoveryScope":{
                "writerEpoch":"original","journalsAllCommits":true,
                "insertPlan":{"fingerprint":"plan"},"receipts":[[1,"observed"]]
            }}]
        "#,
        )
        .unwrap();
        let archive = outside.path().join("profile.zip");
        format::export(source.path(), &archive).unwrap();
        let mut zip = zip::ZipArchive::new(File::open(&archive).unwrap()).unwrap();
        assert!(zip.by_name(".key").is_err());
        assert!(zip.by_name("personal.sqlite").is_err());

        queue(target.path(), &archive).unwrap();
        assert_eq!(
            fs::read_to_string(target.path().join("settings.json")).unwrap(),
            r#"{"ui":{"language":"zh-CN"}}"#
        );
        assert_eq!(pending(target.path()).unwrap(), Some(Ok(())));
        assert_eq!(pending(target.path()).unwrap(), None);
        let history: serde_json::Value =
            serde_json::from_slice(&fs::read(target.path().join("migration-runs.json")).unwrap())
                .unwrap();
        assert_eq!(
            history,
            serde_json::json!([
                {"id":"transfer","outcome":"pending","transferRecoveryScope":{"receipts":[[1,"observed"]]}}
            ])
        );
        assert_eq!(
            fs::read_to_string(target.path().join("settings.json")).unwrap(),
            r#"{"ui":{"language":"en"}}"#
        );
        assert_eq!(
            fs::read(target.path().join("personal.sqlite")).unwrap(),
            b"local database"
        );
        assert_eq!(
            fs::read(target.path().join(".key")).unwrap(),
            b"local-secret-key"
        );
    }

    #[test]
    fn interrupted_install_is_rolled_back_before_opening_the_profile() {
        let (source, target, outside) = roots();
        let archive = outside.path().join("profile.zip");
        format::export(source.path(), &archive).unwrap();
        queue(target.path(), &archive).unwrap();

        let journal = target.path().join(PENDING);
        marker(&journal, INSTALLING).unwrap();
        let path = target.path().join("settings.json");
        move_entry(&path, &journal.join(OLD).join("settings.json")).unwrap();
        move_entry(&journal.join(NEW).join("settings.json"), &path).unwrap();

        assert_eq!(
            pending(target.path()).unwrap(),
            Some(Err(Failure::Unavailable))
        );
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            r#"{"ui":{"language":"zh-CN"}}"#
        );
        assert_eq!(pending(target.path()).unwrap(), None);
    }

    #[test]
    fn unsafe_and_unrecognized_archives_leave_no_pending_restore() {
        let (_, target, outside) = roots();
        for name in ["../escape", ".key", "unexpected.txt"] {
            let file = outside.path().join("invalid.zip");
            let mut zip = ZipWriter::new(File::create(&file).unwrap());
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(b"fixture").unwrap();
            zip.finish().unwrap();
            assert_eq!(queue(target.path(), &file), Err(Failure::InvalidArchive));
            assert!(!target.path().join(PENDING).exists());
        }
        let path = target.path().join("backup.zip");
        assert_eq!(
            format::export(target.path(), &path),
            Err(Failure::PathInsideProfile)
        );
        assert!(!path.exists());
    }
}
