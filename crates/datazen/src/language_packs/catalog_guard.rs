//! Cooperative publication lock for writers that share one Linux catalog.
use rustix::fs::{open, openat, Mode, OFlags};
use std::{
    fmt,
    fs::{self, File, Metadata, TryLockError},
    os::{fd::AsRawFd, unix::fs::{DirBuilderExt, MetadataExt}},
    path::{Path, PathBuf},
};

const LOCK_NAME: &str = ".language-packs-write.lock";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatalogWriteError { Busy, UnsafeDirectory, Unavailable }

impl fmt::Display for CatalogWriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Busy => "language pack catalog is busy",
            Self::UnsafeDirectory => "language pack catalog has an unsafe directory or lock",
            Self::Unavailable => "language pack catalog is unavailable",
        })
    }
}

fn same(a: &Metadata, b: &Metadata) -> bool {
    (a.dev(), a.ino()) == (b.dev(), b.ino())
}

fn catalog_metadata(directory: &File) -> Result<Metadata, CatalogWriteError> {
    let actual = directory.metadata().map_err(|_| CatalogWriteError::Unavailable)?;
    if !actual.is_dir() || actual.mode() & 0o022 != 0 {
        return Err(CatalogWriteError::UnsafeDirectory);
    }
    Ok(actual)
}

pub(super) fn open_catalog(path: &Path) -> Result<File, CatalogWriteError> {
    let fd = open(path, OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty()).map_err(|_| CatalogWriteError::UnsafeDirectory)?;
    let directory = File::from(fd);
    catalog_metadata(&directory)?;
    Ok(directory)
}

// Existing Core filesystem operations are path-based. On Linux their path
// is rooted through the original still-open descriptor, never by re-opening
// the configured app-data path. Keep the borrowed owner alive at call sites.
pub(super) fn anchored_path(directory: &File) -> Result<PathBuf, CatalogWriteError> {
    let actual = catalog_metadata(directory)?;
    let anchor = PathBuf::from(format!("/proc/self/fd/{}", directory.as_raw_fd()));
    let observed = fs::metadata(&anchor).map_err(|_| CatalogWriteError::Unavailable)?;
    if !same(&actual, &observed) { return Err(CatalogWriteError::UnsafeDirectory); }
    Ok(anchor)
}

pub(super) fn recheck_configured(path: &Path, directory: &File) -> Result<(), CatalogWriteError> {
    let current = open_catalog(path)?;
    if !same(&catalog_metadata(directory)?, &catalog_metadata(&current)?) {
        return Err(CatalogWriteError::UnsafeDirectory);
    }
    Ok(())
}

pub(super) fn create_private_stage(path: &Path, catalog: &File) -> Result<File, CatalogWriteError> {
    fs::DirBuilder::new().mode(0o700).create(path).map_err(|_| CatalogWriteError::Unavailable)?;
    let stage = open_catalog(path)?;
    recheck_private_stage(path, &stage, catalog)?;
    Ok(stage)
}

pub(super) fn recheck_private_stage(
    path: &Path, stage: &File, catalog: &File,
) -> Result<(), CatalogWriteError> {
    let live = catalog_metadata(stage)?;
    let catalog = catalog_metadata(catalog)?;
    if live.uid() != catalog.uid() || live.mode() & 0o077 != 0 {
        return Err(CatalogWriteError::UnsafeDirectory);
    }
    recheck_configured(path, stage)
}

/// Owns an open catalog descriptor and its stable cooperative writer lock.
/// Updated writers only; this does not serialize arbitrary external changes.
pub struct CatalogWriteGuard {
    dir: File,
    _lock: File,
}

impl CatalogWriteGuard {
    pub fn try_lock(directory: File) -> Result<Self, CatalogWriteError> {
        let metadata = catalog_metadata(&directory)?;
        let flags = OFlags::RDWR | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
        let lock = File::from(openat(&directory, LOCK_NAME, flags | OFlags::CREATE,
            Mode::RUSR | Mode::WUSR).map_err(|_| CatalogWriteError::UnsafeDirectory)?);
        let owned = lock.metadata().map_err(|_| CatalogWriteError::Unavailable)?;
        if !owned.is_file() || owned.nlink() != 1 || owned.uid() != metadata.uid()
            || owned.mode() & 0o077 != 0 {
            return Err(CatalogWriteError::UnsafeDirectory);
        }
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err(CatalogWriteError::Busy),
            Err(_) => return Err(CatalogWriteError::Unavailable),
        }
        let current = File::from(openat(&directory, LOCK_NAME, flags, Mode::empty())
            .map_err(|_| CatalogWriteError::UnsafeDirectory)?);
        let current = current.metadata().map_err(|_| CatalogWriteError::Unavailable)?;
        if !same(&owned, &current) || current.nlink() != 1 {
            return Err(CatalogWriteError::UnsafeDirectory);
        }
        Ok(Self { dir: directory, _lock: lock })
    }

    pub fn directory(&self) -> &File { &self.dir }
}

/// Existing replacement/backup/removal logic is kept, but the Linux writer
/// refuses unexpected child types before changing either managed tree.
pub(super) fn require_managed_dir(path: &Path) -> Result<(), CatalogWriteError> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() && m.mode() & 0o022 == 0 => Ok(()),
        Ok(_) => Err(CatalogWriteError::UnsafeDirectory),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(CatalogWriteError::Unavailable),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language_packs::{install_from_zip, LanguagePackManager};
    use std::{io::Write, os::unix::fs::symlink};

    #[test]
    fn same_catalog_blocks_actual_core_publication_and_existing_removal() {
        let profile = tempfile::tempdir().unwrap();
        let root = profile.path().join("language-packs");
        fs::create_dir(&root).unwrap();
        let zip_path = profile.path().join("valid.zip");
        let mut zip = zip::ZipWriter::new(File::create(&zip_path).unwrap());
        let opts = zip::write::SimpleFileOptions::default();
        zip.start_file("manifest.json", opts).unwrap();
        zip.write_all(br#"{"packVersion":1,"code":"ja","label":"Japanese","version":"1.0.0"}"#).unwrap();
        zip.start_file("core.json", opts).unwrap();
        zip.write_all(br#"{"common.ok":"OK"}"#).unwrap();
        zip.finish().unwrap();
        install_from_zip(&zip_path, &root).unwrap();
        let target = root.join("ja/core.json");
        let original = fs::read(&target).unwrap();

        let guard = CatalogWriteGuard::try_lock(open_catalog(&root).unwrap()).unwrap();
        let same_root = CatalogWriteGuard::try_lock(open_catalog(&root).unwrap());
        assert!(matches!(same_root, Err(CatalogWriteError::Busy)));
        assert_eq!(install_from_zip(&zip_path, &root).unwrap_err(), CatalogWriteError::Busy.to_string());
        let invalid_path = profile.path().join("invalid.zip");
        let mut zip = zip::ZipWriter::new(File::create(&invalid_path).unwrap());
        zip.start_file("manifest.json", opts).unwrap();
        zip.write_all(b"not a manifest").unwrap();
        zip.start_file("core.json", opts).unwrap();
        zip.write_all(br#"{"common.ok":"OK"}"#).unwrap();
        zip.finish().unwrap();
        // Structurally extractable but malformed manifest is validated
        // before the busy peer lease can be observed.
        assert_ne!(install_from_zip(&invalid_path, &root).unwrap_err(),
            CatalogWriteError::Busy.to_string());
        assert!(!fs::read_dir(&root).unwrap().any(|entry|
            entry.unwrap().file_name().to_string_lossy().starts_with(".staging-")));
        let manager = LanguagePackManager::new(root.clone());
        assert_eq!(manager.remove("ja"), Err(CatalogWriteError::Busy.to_string()));
        assert_eq!(fs::read(&target).unwrap(), original);
        assert!(!root.join("ja.old.bak").exists());
        let distinct = tempfile::tempdir().unwrap();
        assert!(CatalogWriteGuard::try_lock(open_catalog(distinct.path()).unwrap()).is_ok());
        drop(guard);
        install_from_zip(&zip_path, &root).unwrap();
        manager.remove("ja").unwrap();
        assert!(!target.exists());
    }

    #[test]
    fn lock_and_catalog_aliases_fail_closed() {
        let root = tempfile::tempdir().unwrap();
        let neighbor = root.path().join("neighbor");
        fs::write(&neighbor, b"not a lock").unwrap();
        let lock = root.path().join(LOCK_NAME);
        symlink(&neighbor, &lock).unwrap();
        assert!(matches!(CatalogWriteGuard::try_lock(open_catalog(root.path()).unwrap()),
            Err(CatalogWriteError::UnsafeDirectory)));
        fs::remove_file(&lock).unwrap();
        fs::hard_link(&neighbor, &lock).unwrap();
        assert!(matches!(CatalogWriteGuard::try_lock(open_catalog(root.path()).unwrap()),
            Err(CatalogWriteError::UnsafeDirectory)));
        assert_eq!(fs::read(&neighbor).unwrap(), b"not a lock");
        let alias = root.path().join("alias");
        symlink(root.path(), &alias).unwrap();
        assert!(matches!(open_catalog(&alias), Err(CatalogWriteError::UnsafeDirectory)));
    }

    #[test]
    fn configured_path_replacement_cannot_retarget_an_open_catalog() {
        let root = tempfile::tempdir().unwrap();
        let catalog = root.path().join("packs");
        let displaced = root.path().join("old");
        fs::create_dir(&catalog).unwrap();
        fs::write(catalog.join("probe"), b"original").unwrap();
        let original = open_catalog(&catalog).unwrap();
        let anchor = anchored_path(&original).unwrap();
        fs::rename(&catalog, &displaced).unwrap();
        fs::create_dir(&catalog).unwrap();
        fs::write(catalog.join("probe"), b"replacement").unwrap();
        assert_eq!(recheck_configured(&catalog, &original), Err(CatalogWriteError::UnsafeDirectory));
        assert_eq!(fs::read(anchor.join("probe")).unwrap(), b"original");
        assert_eq!(fs::read(catalog.join("probe")).unwrap(), b"replacement");
    }

}
