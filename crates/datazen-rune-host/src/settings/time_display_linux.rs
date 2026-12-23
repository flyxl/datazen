//! Linux descriptor-only settings I/O. Uses the Native diagnostics authority's
//! trusted ancestry and proc-fd regular-file pattern, without taking its
//! consent lock or treating app settings as a source of diagnostic consent.
use super::TimeDisplayRefusal::{self, Stale, Unavailable};
use rustix::fs::{open, openat, Mode, OFlags};
use rustix::io::Errno;
use std::fs::{self, File, Metadata};
use std::io::{Read, Write};
use std::os::{fd::AsRawFd, unix::fs::MetadataExt};
use std::path::{Component, Path, PathBuf};

const LEAF: &str = "settings.json";
const CAP: u64 = 4 * 1024 * 1024;
const DIR_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

pub(super) struct Profile {
    path: PathBuf,
    root: File,
    node: (u64, u64),
}

fn fd_path(file: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

fn node(meta: &Metadata) -> (u64, u64) {
    (meta.dev(), meta.ino())
}

fn owned_profile(metadata: &Metadata) -> bool {
    metadata.is_dir()
        && metadata.uid() == rustix::process::geteuid().as_raw()
        && matches!(metadata.mode() & 0o7777, 0o700 | 0o755)
}

fn open_root(path: &Path) -> Result<File, TimeDisplayRefusal> {
    if !path.is_absolute() || path == Path::new("/") {
        return Err(Unavailable);
    }
    let euid = rustix::process::geteuid().as_raw();
    let mut root = File::from(open("/", DIR_FLAGS, Mode::empty()).map_err(|_| Unavailable)?);
    for component in path.components() {
        match component {
            Component::RootDir => {}
            Component::Normal(name) => {
                let parent = root.metadata().map_err(|_| Unavailable)?;
                if (parent.uid() != 0 && parent.uid() != euid)
                    || (parent.mode() & 0o022 != 0 && parent.mode() & 0o1000 == 0)
                {
                    return Err(Unavailable);
                }
                root = File::from(
                    openat(&root, name, DIR_FLAGS, Mode::empty()).map_err(|_| Unavailable)?,
                );
            }
            _ => return Err(Unavailable),
        }
    }
    if !owned_profile(&root.metadata().map_err(|_| Unavailable)?)
        || fs::read_link(fd_path(&root)).map_err(|_| Unavailable)? != path
    {
        return Err(Unavailable);
    }
    Ok(root)
}

impl Profile {
    #[cfg(test)]
    pub(super) fn open(settings: &Path) -> Result<Self, TimeDisplayRefusal> {
        if settings.file_name().and_then(|n| n.to_str()) != Some(LEAF) {
            return Err(Unavailable);
        }
        let path = settings.parent().ok_or(Unavailable)?.to_path_buf();
        let root = open_root(&path)?;
        Self::from_pinned_root(&path, root)
    }

    pub(super) fn from_pinned_root(path: &Path, root: File) -> Result<Self, TimeDisplayRefusal> {
        let metadata = root.metadata().map_err(|_| Unavailable)?;
        if !owned_profile(&metadata) || fs::read_link(fd_path(&root)).map_err(|_| Stale)? != path {
            return Err(Stale);
        }
        let profile = Self {
            path: path.to_path_buf(),
            root,
            node: node(&metadata),
        };
        profile.ensure_current()?;
        Ok(profile)
    }

    pub(super) fn same_owner(&self, other: &Self) -> bool {
        // A retained root FD prevents reuse of the reviewed inode.
        self.path == other.path && self.node == other.node
    }

    fn ensure_current(&self) -> Result<(), TimeDisplayRefusal> {
        let current = open_root(&self.path).map_err(|_| Stale)?;
        let metadata = current.metadata().map_err(|_| Stale)?;
        if self.node != node(&metadata) {
            return Err(Stale);
        }
        Ok(())
    }

    fn pin_leaf(&self) -> Result<Option<File>, TimeDisplayRefusal> {
        // O_PATH + NOFOLLOW opens metadata only. A FIFO or device never
        // receives a blocking I/O open, and renamed symlinks are not followed.
        match openat(
            &self.root,
            LEAF,
            OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        ) {
            Err(Errno::NOENT) => Ok(None),
            Err(_) => Err(Unavailable),
            Ok(fd) => Ok(Some(File::from(fd))),
        }
    }

    pub(super) fn read(&self) -> Result<SettingsFile, TimeDisplayRefusal> {
        self.ensure_current()?;
        let file = if let Some(pinned) = self.pin_leaf()? {
            let identity = Stamp::checked(&pinned)?;
            let mut read = File::from(
                open(
                    fd_path(&pinned),
                    OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOATIME | OFlags::CLOEXEC,
                    Mode::empty(),
                )
                .map_err(|_| Unavailable)?,
            );
            if Stamp::checked(&read)? != identity {
                return Err(Stale);
            }
            let mut bytes = Vec::with_capacity(identity.length as usize);
            (&mut read)
                .take(CAP + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| Unavailable)?;
            if bytes.len() as u64 != identity.length || Stamp::checked(&read)? != identity {
                return Err(Stale);
            }
            let text = String::from_utf8(bytes).map_err(|_| TimeDisplayRefusal::Malformed)?;
            SettingsFile {
                original: Some(Original {
                    text,
                    identity,
                    pinned,
                }),
            }
        } else {
            SettingsFile { original: None }
        };
        self.ensure_current()?;
        let current = self.pin_leaf()?.map(|f| Stamp::checked(&f)).transpose()?;
        if current != file.stamp() {
            return Err(Stale);
        }
        Ok(file)
    }

    #[cfg(test)]
    pub(super) fn publish(
        &self,
        observed: &SettingsFile,
        updated: &str,
    ) -> Result<(), TimeDisplayRefusal> {
        self.publish_checked(observed, updated, || Ok(()))
    }

    pub(super) fn publish_checked(
        &self,
        observed: &SettingsFile,
        updated: &str,
        still_approved: impl FnOnce() -> Result<(), TimeDisplayRefusal>,
    ) -> Result<(), TimeDisplayRefusal> {
        self.publish_inner(observed, updated, || {}, still_approved)
    }

    #[cfg(test)]
    pub(super) fn publish_with_race(
        &self,
        observed: &SettingsFile,
        updated: &str,
        concurrent_change: impl FnOnce(),
    ) -> Result<(), TimeDisplayRefusal> {
        self.publish_inner(observed, updated, concurrent_change, || Ok(()))
    }

    fn publish_inner(
        &self,
        observed: &SettingsFile,
        updated: &str,
        check_hook: impl FnOnce(),
        still_approved: impl FnOnce() -> Result<(), TimeDisplayRefusal>,
    ) -> Result<(), TimeDisplayRefusal> {
        if updated.len() as u64 > CAP {
            return Err(Unavailable);
        }
        self.check_observed(observed)?;
        // Refuse replacing a read-only file by atomic rename, including
        // when the process euid could override the file's permissions.
        if observed
            .original
            .as_ref()
            .is_some_and(|file| file.identity.mode & 0o200 == 0)
        {
            return Err(Unavailable);
        }
        let pinned_root = fd_path(&self.root);
        let mut stage = tempfile::Builder::new()
            .prefix(".settings-time-display-")
            .tempfile_in(&pinned_root)
            .map_err(|_| Unavailable)?;
        stage
            .write_all(updated.as_bytes())
            .map_err(|_| Unavailable)?;
        if let Some(original) = &observed.original {
            // Open only the already verified inode.
            let writable = File::from(
                open(
                    fd_path(&original.pinned),
                    OFlags::WRONLY | OFlags::NONBLOCK | OFlags::CLOEXEC,
                    Mode::empty(),
                )
                .map_err(|_| Unavailable)?,
            );
            if Stamp::checked(&writable)? != original.identity {
                return Err(Stale);
            }
            let metadata = writable.metadata().map_err(|_| Unavailable)?;
            stage
                .as_file()
                .set_permissions(metadata.permissions())
                .map_err(|_| Unavailable)?;
        }
        stage.as_file().sync_all().map_err(|_| Unavailable)?;

        // Do not overwrite edits observed after loading this document.
        // These final checks are deliberately best effort: uncoordinated
        // writers can still race the following publish syscall. The retained
        // root FD prevents redirecting the publish to a replacement profile.
        check_hook();
        verify_stage(&self.root, &stage)?;
        self.check_observed(observed)?;
        still_approved()?;
        let destination = pinned_root.join(LEAF);
        if observed.original.is_some() {
            stage.persist(destination).map_err(|_| Unavailable)?;
        } else {
            stage.persist_noclobber(destination).map_err(|error| {
                if error.error.kind() == std::io::ErrorKind::AlreadyExists {
                    Stale
                } else {
                    Unavailable
                }
            })?;
        }
        Ok(())
    }

    fn check_observed(&self, observed: &SettingsFile) -> Result<(), TimeDisplayRefusal> {
        let current = self.read()?;
        if current.stamp() != observed.stamp() || current.text() != observed.text() {
            return Err(Stale);
        }
        Ok(())
    }
}

fn verify_stage(root: &File, stage: &tempfile::NamedTempFile) -> Result<(), TimeDisplayRefusal> {
    let name = stage.path().file_name().ok_or(Unavailable)?;
    let named = File::from(
        openat(
            root,
            name,
            OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|_| Unavailable)?,
    );
    if Stamp::checked(&named)? != Stamp::checked(stage.as_file())? {
        return Err(Stale);
    }
    Ok(())
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct Stamp {
    node: (u64, u64),
    length: u64,
    mode: u32,
    modified: (i64, i64),
    changed: (i64, i64),
}

impl Stamp {
    fn checked(file: &File) -> Result<Self, TimeDisplayRefusal> {
        let m = file.metadata().map_err(|_| Unavailable)?;
        if !m.is_file()
            || m.uid() != rustix::process::geteuid().as_raw()
            || m.nlink() != 1
            || m.mode() & 0o7022 != 0
            || m.len() > CAP
        {
            return Err(Unavailable);
        }
        Ok(Self {
            node: node(&m),
            length: m.len(),
            mode: m.mode(),
            modified: (m.mtime(), m.mtime_nsec()),
            changed: (m.ctime(), m.ctime_nsec()),
        })
    }
}

struct Original {
    text: String,
    identity: Stamp,
    pinned: File,
}

pub(super) struct SettingsFile {
    original: Option<Original>,
}

impl SettingsFile {
    pub(super) fn text(&self) -> &str {
        self.original.as_ref().map_or("{}", |o| o.text.as_str())
    }

    fn stamp(&self) -> Option<Stamp> {
        self.original.as_ref().map(|o| o.identity)
    }
}
