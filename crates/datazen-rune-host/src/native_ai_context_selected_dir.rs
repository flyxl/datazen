//! Linux binding for a path from the typed Rune directory chooser, not typed
//! text. A chooser result identifies a path, not a persistent portal grant.
use std::{
    ffi::OsStr,
    fs::File,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
};

use rustix::fs::{open, openat, Mode, OFlags};

const DIR: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

pub(crate) struct SelectedDirectory {
    path: PathBuf,
    selected: File,
}

impl SelectedDirectory {
    #[cfg(any(test, feature = "native-ai-context-durable"))]
    pub(super) fn revalidate_with_path(&self) -> Option<(&Path, File)> {
        Some((&self.path, self.revalidate()?))
    }

    /// Invoke only after the current owner's successful Folder callback.
    pub(crate) fn capture(path: PathBuf) -> Option<Self> {
        let selected = open_exact(&path)?;
        Some(Self { path, selected })
    }

    /// Refuse renamed/replaced paths while this live selection exists.
    pub(crate) fn revalidate(&self) -> Option<File> {
        let current = open_exact(&self.path)?;
        let original = self.selected.metadata().ok()?;
        let refreshed = current.metadata().ok()?;
        (original.dev() == refreshed.dev() && original.ino() == refreshed.ino()).then_some(current)
    }
}

pub(super) fn open_exact(path: &Path) -> Option<File> {
    let current = open_directory_path(path)?;
    let metadata = current.metadata().ok()?;
    // Durable context access keeps the narrow private-user cohort.
    (metadata.uid() == rustix::process::geteuid().as_raw() && metadata.mode() & 0o7777 == 0o700)
        .then_some(current)
}

fn open_directory_path(path: &Path) -> Option<File> {
    if ["/run", "/proc", "/sys", "/dev"]
        .iter()
        .any(|root| path.starts_with(root))
    {
        return None;
    }
    let bytes = path.as_os_str().as_bytes();
    if bytes.len() > 4096 || !bytes.starts_with(b"/") {
        return None;
    }
    let mut current = File::from(open("/", DIR, Mode::empty()).ok()?);
    // Reject dot segments, empty components, trailing slash and system root.
    for name in bytes[1..].split(|b| *b == b'/') {
        if name.is_empty() || name == b"." || name == b".." {
            return None;
        }
        current = File::from(openat(&current, OsStr::from_bytes(name), DIR, Mode::empty()).ok()?);
    }
    Some(current)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_selection_refuses_replacement_and_noncanonical_input() {
        let fixture = tempfile::tempdir().unwrap();
        let path = fixture.path().canonicalize().unwrap().join("target");
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&path)
            .unwrap();
        let live = SelectedDirectory::capture(path.clone()).unwrap();
        assert!(live.revalidate().is_some());
        assert!(SelectedDirectory::capture(path.join("..")).is_none());
        assert!(SelectedDirectory::capture("relative".into()).is_none());
        std::fs::rename(&path, path.with_extension("old")).unwrap();
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&path)
            .unwrap();
        assert!(live.revalidate().is_none());
    }
}
