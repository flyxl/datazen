//! Native Linux authority for the dedicated, app-owned startup diagnostics
//! consent record. Ordinary settings are not a source of consent.
use rustix::{
    fs::{
        fchmod, flock, linkat, open, openat, renameat, unlinkat, AtFlags, FlockOperation, Mode,
        OFlags, CWD,
    },
    io::Errno,
};
use serde::de::{self, Deserialize, Deserializer, MapAccess, Visitor};
use std::{
    ffi::OsStr,
    fmt,
    fs::{File, Metadata},
    io::{Read, Write},
    os::{fd::AsRawFd, unix::fs::MetadataExt},
    path::{Component, Path, PathBuf},
};

#[path = "startup_diagnostics_disk.rs"]
mod disk;
pub use disk::{Publication, StartupEvent};

pub const CONSENT_FILE: &str = "startup-diagnostics-consent-v1.json";
const CONSENT_STAGE: &str = ".startup-diagnostics-consent-v1.stage";
const MAX_CONSENT_BYTES: usize = 256;
const YES: &[u8] = b"{\"version\":1,\"enabled\":true}\n";
const NO: &[u8] = b"{\"version\":1,\"enabled\":false}\n";
const NOFOLLOW_PATH: OFlags = OFlags::PATH.union(OFlags::NOFOLLOW).union(OFlags::CLOEXEC);
const DIR_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);
const MODE_FILE: Mode = Mode::RUSR.union(Mode::WUSR);

pub struct DefaultProfile<'a> {
    pub connections: &'a Path,
    /// True whenever the override variable exists, even if empty.
    pub override_present: bool,
    pub xdg_data_home: Option<&'a OsStr>,
    pub home: Option<&'a OsStr>,
}

impl DefaultProfile<'_> {
    /// Lexical eligibility only. Capture must still verify the live root.
    pub fn app_root_matches(&self, data_dir: &Path) -> bool {
        self.expected_root().as_deref() == Some(data_dir)
    }

    fn expected_root(&self) -> Option<PathBuf> {
        if self.override_present {
            return None;
        }
        let base = self.xdg_data_home.map(PathBuf::from).or_else(|| {
            self.home
                .map(|home| PathBuf::from(home).join(".local/share"))
        })?;
        let expected = base.join("datazen-native");
        (base.is_absolute()
            && self.connections == expected.join("connections.json")
            && expected
                .components()
                .all(|c| matches!(c, Component::RootDir | Component::Normal(_))))
        .then_some(expected)
    }
}

/// In-memory proof of the displayed state, tied to the verified profile and
/// exact optional consent inode. Do not serialize this proof into settings.
#[derive(Clone, Eq, PartialEq)]
pub struct ConsentRevision {
    root: (u64, u64),
    file: Option<FileSnapshot>,
}

pub enum ConsentState {
    NotConfigured(ConsentRevision),
    Disabled(ConsentRevision),
    Enabled(ConsentRevision),
    Busy,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConsentPersistence {
    Unchanged,
    Saved,
    SavedDurabilityUnknown,
    Stale,
    Busy,
    Unavailable,
}

fn verified_path(dir: &File, expected: &Path) -> bool {
    std::fs::read_link(fd_path(dir)).ok().as_deref() == Some(expected)
}

fn fd_path(file: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

fn owned_profile_dir(file: &File) -> bool {
    file.metadata().ok().is_some_and(|m| {
        m.is_dir()
            && m.uid() == rustix::process::geteuid().as_raw()
            && matches!(m.mode() & 0o7777, 0o700 | 0o755)
    })
}

fn private_regular(file: &File) -> bool {
    file.metadata()
        .ok()
        .is_some_and(|m| private_regular_metadata(&m))
}

fn private_regular_metadata(m: &Metadata) -> bool {
    m.is_file()
        && m.uid() == rustix::process::geteuid().as_raw()
        && m.mode() & 0o7777 == 0o600
        && m.nlink() == 1
}

// A different local uid must not be able to rename any component we traverse.
// A sticky directory such as /tmp is acceptable only when its owner and the
// next directory's owner are trusted (the latter is checked on the next step,
// or by owned_profile_dir for the profile itself). Same-uid/root changes are not a
// security boundary; the publication uses retained descriptors, never a
// reopened destination path.
fn trusted_ancestor(dir: &File, euid: u32) -> bool {
    dir.metadata().ok().is_some_and(|meta| {
        meta.is_dir()
            && (meta.uid() == 0 || meta.uid() == euid)
            && (meta.mode() & 0o022 == 0 || meta.mode() & 0o1000 != 0)
    })
}

fn profile_dir(profile: DefaultProfile<'_>) -> Option<(PathBuf, File)> {
    let expected = profile.expected_root()?;
    let dir = open_verified_root(&expected)?;
    Some((expected, dir))
}

fn open_verified_root(expected: &Path) -> Option<File> {
    let mut dir = File::from(open("/", DIR_FLAGS, Mode::empty()).ok()?);
    let euid = rustix::process::geteuid().as_raw();
    for component in expected.components() {
        match component {
            Component::RootDir => {}
            Component::Normal(name) => {
                if !trusted_ancestor(&dir, euid) {
                    return None;
                }
                dir = File::from(openat(&dir, name, DIR_FLAGS, Mode::empty()).ok()?);
            }
            _ => return None,
        }
    }
    if !owned_profile_dir(&dir) || !verified_path(&dir, expected) {
        return None;
    }
    Some(dir)
}

#[derive(Clone, Eq, PartialEq)]
struct FileSnapshot {
    object: (u64, u64),
    mode: u32,
    len: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

impl FileSnapshot {
    fn snapshot(m: Metadata) -> Self {
        Self {
            object: (m.dev(), m.ino()),
            mode: m.mode(),
            len: m.len(),
            modified: (m.mtime(), m.mtime_nsec()),
            changed: (m.ctime(), m.ctime_nsec()),
        }
    }
}

// Bracket the app's existing repository open with the same anchored store.
// The repository's normal path-based parser is unchanged. A different uid
// cannot replace a component in verified ancestry; there is no cross-process
// lock against deliberate concurrent changes by the owner/root.
pub struct ProfileAnchor {
    path: PathBuf,
    root: File,
    store: File,
    store_identity: FileSnapshot,
}

impl ProfileAnchor {
    pub fn capture(profile: DefaultProfile<'_>) -> Option<Self> {
        let (path, root) = profile_dir(profile)?;
        Self::from_root(path, root)
    }

    pub fn app_root_matches(&self, data_dir: &Path) -> bool {
        self.path == data_dir
    }

    /// Clone only the already verified profile directory, not the connection
    /// store descriptor. The Time Display port is responsible for limiting
    /// operations to its one reserved settings leaf.
    pub(crate) fn try_clone_current_root(&self) -> Option<File> {
        if !self.is_current() {
            return None;
        }
        let root = self.root.try_clone().ok()?;
        self.is_current().then_some(root)
    }

    /// Bind saved projection receipts to the exact private connection-store
    /// revision without reading or serializing credentials.
    #[cfg(any(
        feature = "native-workflow-widget-run",
        feature = "native-legacy-dashboard-report"
    ))]
    pub(crate) fn workflow_projection_store_revision(&self) -> Option<[u8; 32]> {
        use sha2::{Digest, Sha256};
        if !self.is_current() {
            return None;
        }
        let s = &self.store_identity;
        let mut hash = Sha256::new();
        hash.update(b"datazen-workflow-projection-connection-store-v1");
        for n in [s.object.0, s.object.1, u64::from(s.mode), s.len] {
            hash.update(n.to_le_bytes());
        }
        for n in [s.modified.0, s.modified.1, s.changed.0, s.changed.1] {
            hash.update(n.to_le_bytes());
        }
        self.is_current().then(|| hash.finalize().into())
    }

    /// Duplicate the existing verified descriptors for initial startup
    /// handoff. Never admit a newly resolved connection store here.
    pub fn try_clone_current(&self) -> Option<Self> {
        if !self.is_current() {
            return None;
        }
        let cloned = Self {
            path: self.path.clone(),
            root: self.root.try_clone().ok()?,
            store: self.store.try_clone().ok()?,
            store_identity: self.store_identity.clone(),
        };
        (self.is_current() && cloned.is_current()).then_some(cloned)
    }

    /// Re-pin an ordinary changed connection store without adopting a
    /// replacement profile root. Intended for a long-lived host adapter.
    pub fn renew_existing(&self) -> Option<Self> {
        let root = open_verified_root(&self.path)?;
        if inode(&root)? != inode(&self.root)? {
            return None;
        }
        Self::from_root(self.path.clone(), root)
    }

    fn from_root(path: PathBuf, root: File) -> Option<Self> {
        // Inspect connection-store metadata only, not its credential bytes.
        let store = Self::store(&root)?;
        let store_identity = Self::store_identity(&store)?;
        let proof = Self {
            path,
            root,
            store,
            store_identity,
        };
        proof.is_current().then_some(proof)
    }

    fn store(root: &File) -> Option<File> {
        Some(File::from(
            openat(root, "connections.json", NOFOLLOW_PATH, Mode::empty()).ok()?,
        ))
    }

    fn store_identity(file: &File) -> Option<FileSnapshot> {
        let metadata = file.metadata().ok()?;
        private_regular_metadata(&metadata).then(|| FileSnapshot::snapshot(metadata))
    }

    pub fn is_current(&self) -> bool {
        owned_profile_dir(&self.root)
            && verified_path(&self.root, &self.path)
            && Self::store_identity(&self.store).as_ref() == Some(&self.store_identity)
            && Self::store(&self.root)
                .and_then(|file| Self::store_identity(&file))
                .as_ref()
                == Some(&self.store_identity)
    }

    fn lock(&self, exclusive: bool) -> Result<File, LockFailure> {
        if !self.is_current() {
            return Err(LockFailure::Unavailable);
        }
        // openat(".") gives an independent open-file description. Reusing
        // or dup'ing the root could convert our own shared lock to exclusive.
        let fd = File::from(
            openat(&self.root, ".", DIR_FLAGS, Mode::empty())
                .map_err(|_| LockFailure::Unavailable)?,
        );
        let operation = if exclusive {
            FlockOperation::NonBlockingLockExclusive
        } else {
            FlockOperation::NonBlockingLockShared
        };
        match flock(&fd, operation) {
            Ok(()) if self.is_current() => Ok(fd),
            Err(Errno::WOULDBLOCK) => Err(LockFailure::Busy),
            _ => Err(LockFailure::Unavailable),
        }
    }

    pub fn read_consent(&self) -> ConsentState {
        let _lock = match self.lock(false) {
            Ok(lock) => lock,
            Err(LockFailure::Busy) => return ConsentState::Busy,
            Err(LockFailure::Unavailable) => return ConsentState::Unavailable,
        };
        let (Ok(entry), Some(root)) = (ConsentEntry::read(&self.root), inode(&self.root)) else {
            return ConsentState::Unavailable;
        };
        if !self.is_current() || !entry.is_current(&self.root) {
            return ConsentState::Unavailable;
        }
        let revision = entry.revision(root);
        match entry {
            ConsentEntry::Absent => ConsentState::NotConfigured(revision),
            ConsentEntry::Present(consent) if consent.enabled => ConsentState::Enabled(revision),
            ConsentEntry::Present(_) => ConsentState::Disabled(revision),
        }
    }

    /// Save after an explicit user-initiated change against the displayed
    /// revision; never normalize invalid existing input or migrate Legacy.
    pub fn persist_consent(&self, expected: &ConsentRevision, enabled: bool) -> ConsentPersistence {
        let _lock = match self.lock(true) {
            Ok(lock) => lock,
            Err(LockFailure::Busy) => return ConsentPersistence::Busy,
            Err(LockFailure::Unavailable) => return ConsentPersistence::Unavailable,
        };
        let (Ok(entry), Some(root)) = (ConsentEntry::read(&self.root), inode(&self.root)) else {
            return ConsentPersistence::Unavailable;
        };
        if !self.is_current() {
            return ConsentPersistence::Unavailable;
        }
        if entry.revision(root) != *expected || !entry.is_current(&self.root) {
            return ConsentPersistence::Stale;
        }
        if entry.enabled() == enabled {
            return ConsentPersistence::Unchanged;
        }
        self.write_consent(&entry, enabled, || {})
    }

    fn write_consent(
        &self,
        entry: &ConsentEntry,
        enabled: bool,
        before_commit: impl FnOnce(),
    ) -> ConsentPersistence {
        let bytes = if enabled { YES } else { NO };
        let Some(stage) = stage_bytes(&self.root, bytes) else {
            return ConsentPersistence::Unavailable;
        };
        match entry {
            ConsentEntry::Absent => {
                before_commit();
                if !self.is_current() {
                    return ConsentPersistence::Unavailable;
                }
                if !entry.is_current(&self.root) {
                    return ConsentPersistence::Stale;
                }
                match linkat(
                    CWD,
                    fd_path(&stage),
                    &self.root,
                    CONSENT_FILE,
                    AtFlags::SYMLINK_FOLLOW,
                ) {
                    Ok(()) => (),
                    Err(Errno::EXIST) => return ConsentPersistence::Stale,
                    Err(_) => return ConsentPersistence::Unavailable,
                }
            }
            ConsentEntry::Present(_) => {
                // An unnamed inode cannot be renamed. Claim a fixed staging
                // entry without clobbering anything and never adopt a stale
                // namesake. Cooperation here is serialized by the root flock.
                if linkat(
                    CWD,
                    fd_path(&stage),
                    &self.root,
                    CONSENT_STAGE,
                    AtFlags::SYMLINK_FOLLOW,
                )
                .is_err()
                {
                    return ConsentPersistence::Unavailable;
                }
                let linked = LinkedStage {
                    root: &self.root,
                    stage: &stage,
                };
                before_commit();
                if !self.is_current() {
                    return ConsentPersistence::Unavailable;
                }
                if !entry.is_current(&self.root) {
                    return ConsentPersistence::Stale;
                }
                if !linked.has_exact_bytes(bytes)
                    || renameat(&self.root, CONSENT_STAGE, &self.root, CONSENT_FILE).is_err()
                {
                    return ConsentPersistence::Unavailable;
                }
            }
        }
        if self.root.sync_all().is_ok() {
            ConsentPersistence::Saved
        } else {
            ConsentPersistence::SavedDurabilityUnknown
        }
    }
}

enum LockFailure {
    Busy,
    Unavailable,
}

fn inode(file: &File) -> Option<(u64, u64)> {
    let m = file.metadata().ok()?;
    Some((m.dev(), m.ino()))
}

// O_PATH | O_NOFOLLOW opens metadata only, including on symlinks, FIFOs,
// and devices. The caller validates regular type before reopening for I/O.
fn open_entry(root: &File, name: &str) -> Result<Option<File>, ()> {
    match openat(root, name, NOFOLLOW_PATH, Mode::empty()) {
        Ok(fd) => Ok(Some(File::from(fd))),
        Err(Errno::NOENT) => Ok(None),
        Err(_) => Err(()),
    }
}

fn checked_metadata(
    file: &File,
    max: usize,
    permitted: &impl Fn(&Metadata) -> bool,
) -> Option<FileSnapshot> {
    let m = file.metadata().ok()?;
    (permitted(&m) && (1..=max as u64).contains(&m.len())).then(|| FileSnapshot::snapshot(m))
}

fn read_regular(
    pinned: &File,
    cap: usize,
    permitted: impl Fn(&Metadata) -> bool,
) -> Option<(FileSnapshot, Vec<u8>)> {
    let identity = checked_metadata(pinned, cap, &permitted)?;
    let mut readable = File::from(
        open(
            fd_path(pinned),
            OFlags::RDONLY | OFlags::NOATIME | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .ok()?,
    );
    if checked_metadata(&readable, cap, &permitted)? != identity {
        return None;
    }
    let mut bytes = Vec::with_capacity(identity.len as usize);
    (&mut readable)
        .take(cap as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 != identity.len
        || checked_metadata(&readable, cap, &permitted)? != identity
    {
        return None;
    }
    Some((identity, bytes))
}

struct ConsentV1(bool);
impl<'de> Deserialize<'de> for ConsentV1 {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct ExactMap;
        impl<'de> Visitor<'de> for ExactMap {
            type Value = ConsentV1;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a version 1 startup diagnostic consent object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let (mut version, mut enabled) = (None, None);
                while let Some(name) = map.next_key::<String>()? {
                    match name.as_str() {
                        "version" if version.is_none() => version = Some(map.next_value::<u32>()?),
                        "enabled" if enabled.is_none() => enabled = Some(map.next_value::<bool>()?),
                        _ => return Err(de::Error::custom("invalid startup diagnostic consent")),
                    }
                }
                if version != Some(1) {
                    return Err(de::Error::custom(
                        "invalid startup diagnostic consent version",
                    ));
                }
                enabled
                    .map(ConsentV1)
                    .ok_or_else(|| de::Error::missing_field("enabled"))
            }
        }
        d.deserialize_map(ExactMap)
    }
}

struct SavedConsent {
    pinned: File,
    identity: FileSnapshot,
    root_identity: (u64, u64),
    enabled: bool,
}

impl SavedConsent {
    fn is_current(&self, root: &File) -> bool {
        // Advisory locking only serializes cooperating callers. Revalidate
        // through the retained descriptors at the point of publication.
        inode(root) == Some(self.root_identity)
            && checked_metadata(&self.pinned, MAX_CONSENT_BYTES, &private_regular_metadata).as_ref()
                == Some(&self.identity)
            && open_entry(root, CONSENT_FILE)
                .ok()
                .flatten()
                .and_then(|file| {
                    checked_metadata(&file, MAX_CONSENT_BYTES, &private_regular_metadata)
                })
                .as_ref()
                == Some(&self.identity)
    }
}

enum ConsentEntry {
    Absent,
    Present(SavedConsent),
}

impl ConsentEntry {
    fn read(root: &File) -> Result<Self, ()> {
        let Some(pinned) = open_entry(root, CONSENT_FILE)? else {
            return Ok(Self::Absent);
        };
        let root_identity = inode(root).ok_or(())?;
        let (identity, bytes) =
            read_regular(&pinned, MAX_CONSENT_BYTES, private_regular_metadata).ok_or(())?;
        let ConsentV1(enabled) = serde_json::from_slice(&bytes).map_err(|_| ())?;
        let consent = SavedConsent {
            pinned,
            identity,
            root_identity,
            enabled,
        };
        consent
            .is_current(root)
            .then_some(Self::Present(consent))
            .ok_or(())
    }

    fn enabled(&self) -> bool {
        matches!(self, Self::Present(consent) if consent.enabled)
    }

    fn revision(&self, root: (u64, u64)) -> ConsentRevision {
        let file = match self {
            Self::Absent => None,
            Self::Present(consent) => Some(consent.identity.clone()),
        };
        ConsentRevision { root, file }
    }

    fn is_current(&self, root: &File) -> bool {
        match self {
            Self::Absent => matches!(open_entry(root, CONSENT_FILE), Ok(None)),
            Self::Present(consent) => consent.is_current(root),
        }
    }
}

fn stage_bytes(root: &File, bytes: &[u8]) -> Option<File> {
    // No named fallback. Sync file before any directory entry is published.
    let mut stage = File::from(
        openat(
            root,
            ".",
            OFlags::WRONLY | OFlags::TMPFILE | OFlags::CLOEXEC,
            MODE_FILE,
        )
        .ok()?,
    );
    fchmod(&stage, MODE_FILE).ok()?;
    stage.write_all(bytes).ok()?;
    stage.sync_all().ok()?;
    Some(stage)
}

struct LinkedStage<'a> {
    root: &'a File,
    stage: &'a File,
}

impl LinkedStage<'_> {
    fn has_exact_bytes(&self, bytes: &[u8]) -> bool {
        let Some((snapshot, data)) =
            read_regular(self.stage, MAX_CONSENT_BYTES, private_regular_metadata)
        else {
            return false;
        };
        data == bytes
            && open_entry(self.root, CONSENT_STAGE)
                .ok()
                .flatten()
                .and_then(|file| {
                    checked_metadata(&file, MAX_CONSENT_BYTES, &private_regular_metadata)
                })
                .as_ref()
                == Some(&snapshot)
    }

    fn still_names_staged_inode(&self) -> bool {
        let Some(identity) = inode(self.stage) else {
            return false;
        };
        open_entry(self.root, CONSENT_STAGE)
            .ok()
            .flatten()
            .and_then(|file| inode(&file))
            == Some(identity)
    }
}

impl Drop for LinkedStage<'_> {
    fn drop(&mut self) {
        // Only clean our exact staged inode when still named. Never delete
        // another entry (or any consent record or diagnostics).
        if self.still_names_staged_inode() {
            let _ = unlinkat(self.root, CONSENT_STAGE, AtFlags::empty());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        os::unix::fs::{symlink, PermissionsExt},
    };

    struct Lab {
        scratch: tempfile::TempDir,
        root: PathBuf,
        store: PathBuf,
        consent: PathBuf,
    }

    impl Lab {
        fn new() -> Self {
            let scratch = tempfile::tempdir().unwrap();
            let root = scratch
                .path()
                .canonicalize()
                .unwrap()
                .join("datazen-native");
            fs::create_dir(&root).unwrap();
            fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
            let store = root.join("connections.json");
            Self::write_private(&store, br#"{"connections":[]}"#);
            let consent = root.join(CONSENT_FILE);
            Self {
                scratch,
                root,
                store,
                consent,
            }
        }

        fn anchor(&self) -> ProfileAnchor {
            let profile = DefaultProfile {
                connections: &self.store,
                override_present: false,
                xdg_data_home: self.root.parent().map(Path::as_os_str),
                home: None,
            };
            assert!(profile.app_root_matches(&self.root));
            let anchor = ProfileAnchor::capture(profile).unwrap();
            assert!(anchor.app_root_matches(&self.root));
            anchor
        }

        fn private(&self, data: &[u8]) {
            Self::write_private(&self.consent, data);
        }

        fn write_private(path: &Path, data: &[u8]) {
            fs::write(path, data).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
        }

        fn diagnostics(&self) -> PathBuf {
            self.root.join("diagnostics-v1")
        }
    }

    fn revision(state: ConsentState) -> ConsentRevision {
        match state {
            ConsentState::NotConfigured(r)
            | ConsentState::Enabled(r)
            | ConsentState::Disabled(r) => r,
            _ => panic!("expected a usable synthetic revision"),
        }
    }

    fn publish(anchor: ProfileAnchor) -> Publication {
        anchor.publish_after_open([Some(StartupEvent::GuiStarting), None, None])
    }

    #[test]
    fn absent_default_and_legacy_settings_never_enroll_without_explicit_write() {
        let f = Lab::new();
        let settings = f.root.join("settings.json");
        let old = br#"{"nativeStartupFileLogging":{"version":1,"enabled":false},"nativeStartupFileLogging":{"version":1,"enabled":true},"logLevel":"trace"}"#;
        fs::write(&settings, old).unwrap();
        let anchor = f.anchor();
        let ConsentState::NotConfigured(displayed) = anchor.read_consent() else {
            panic!("missing consent");
        };
        assert_eq!(
            anchor.persist_consent(&displayed, false),
            ConsentPersistence::Unchanged
        );
        assert_eq!(publish(f.anchor()), Publication::NotEnabled);
        assert!(!f.consent.exists());
        assert!(!f.diagnostics().exists());
        // Simulate an unrelated Settings save which normalizes duplicate keys.
        let normal: serde_json::Value = serde_json::from_slice(old).unwrap();
        fs::write(&settings, serde_json::to_vec(&normal).unwrap()).unwrap();
        assert_eq!(publish(f.anchor()), Publication::NotEnabled);
        assert!(!f.consent.exists() && !f.diagnostics().exists());
    }

    #[test]
    fn explicit_atomic_enable_disable_and_preserve_existing_diagnostics() {
        let f = Lab::new();
        let anchor = f.anchor();
        let before = revision(anchor.read_consent());
        assert_eq!(
            anchor.persist_consent(&before, true),
            ConsentPersistence::Saved
        );
        assert_eq!(fs::read(&f.consent).unwrap(), YES);
        let enabled_inode = fs::symlink_metadata(&f.consent).unwrap();
        assert!(enabled_inode.is_file());
        assert_eq!(
            (enabled_inode.mode() & 0o7777, enabled_inode.nlink()),
            (0o600, 1)
        );
        assert!(
            !f.diagnostics().exists(),
            "the consent writer itself never emits a log"
        );
        let ConsentState::Enabled(enabled) = anchor.read_consent() else {
            panic!("expected enabled");
        };
        assert_eq!(
            anchor.persist_consent(&before, false),
            ConsentPersistence::Stale
        );
        assert_eq!(
            anchor.persist_consent(&enabled, true),
            ConsentPersistence::Unchanged
        );
        assert_eq!(publish(f.anchor()), Publication::Published);
        let first = fs::read(f.diagnostics().join("startup-00.jsonl")).unwrap();

        assert_eq!(
            anchor.persist_consent(&enabled, false),
            ConsentPersistence::Saved
        );
        let disabled = fs::symlink_metadata(&f.consent).unwrap();
        assert_ne!(enabled_inode.ino(), disabled.ino());
        assert_eq!((disabled.mode() & 0o7777, disabled.nlink()), (0o600, 1));
        assert_eq!(fs::read(&f.consent).unwrap(), NO);
        assert!(matches!(anchor.read_consent(), ConsentState::Disabled(_)));
        assert!(!f.root.join(CONSENT_STAGE).exists());
        assert_eq!(publish(f.anchor()), Publication::NotEnabled);
        assert_eq!(fs::read_dir(f.diagnostics()).unwrap().count(), 1);
        assert_eq!(
            fs::read(f.diagnostics().join("startup-00.jsonl")).unwrap(),
            first
        );
    }

    #[test]
    fn same_value_replacement_and_different_root_invalidate_displayed_revision() {
        let f = Lab::new();
        let g = Lab::new();
        f.private(YES);
        g.private(YES);
        let anchor = f.anchor();
        let expected = revision(anchor.read_consent());
        assert_eq!(
            g.anchor().persist_consent(&expected, false),
            ConsentPersistence::Stale
        );
        let replacement = f.root.join("synthetic-other-record");
        Lab::write_private(&replacement, YES);
        fs::rename(&replacement, &f.consent).unwrap();
        assert_eq!(
            anchor.persist_consent(&expected, false),
            ConsentPersistence::Stale
        );
        assert_eq!(fs::read(&f.consent).unwrap(), YES);
        assert!(!f.root.join(CONSENT_STAGE).exists());
    }

    #[test]
    fn renew_accepts_connections_save_but_never_another_app_root() {
        let f = Lab::new();
        let original = f.anchor();
        let absent = revision(original.read_consent());
        let replacement = f.root.join("new-store");
        Lab::write_private(&replacement, br#"{"connections":[],"synthetic":true}"#);
        fs::rename(&replacement, &f.store).unwrap();
        assert!(!original.is_current());
        assert!(matches!(original.read_consent(), ConsentState::Unavailable));
        let fresh = original.renew_existing().unwrap();
        assert_eq!(
            fresh.persist_consent(&absent, true),
            ConsentPersistence::Saved
        );
        let old = f.scratch.path().join("old-profile");
        fs::rename(&f.root, &old).unwrap();
        fs::create_dir(&f.root).unwrap();
        fs::set_permissions(&f.root, fs::Permissions::from_mode(0o755)).unwrap();
        Lab::write_private(&f.store, b"{}");
        assert!(original.renew_existing().is_none());
        assert!(!f.consent.exists());
    }

    #[test]
    fn initial_anchor_clone_never_repins_a_replacement_store_under_the_same_root() {
        let f = Lab::new();
        f.private(YES);
        let original = f.anchor();
        let approved = original.try_clone_current().unwrap();
        let replacement = f.root.join("synthetic-replacement-store");
        Lab::write_private(&replacement, br#"{"connections":[]}"#);
        fs::rename(&replacement, &f.store).unwrap();
        assert!(
            original.renew_existing().is_some(),
            "Settings may deliberately re-pin later"
        );
        assert!(
            original.try_clone_current().is_none(),
            "initial attach cannot approve that replacement"
        );
        assert!(!approved.is_current());
        assert_eq!(publish(approved), Publication::UnverifiedProfile);
        assert!(!f.diagnostics().exists());
    }

    #[test]
    fn root_lock_serializes_separate_descriptions_and_busy_never_emits() {
        let f = Lab::new();
        f.private(YES);
        let first = f.anchor();
        let other = f.anchor();
        let enabled = revision(first.read_consent());
        let exclusive = first.lock(true).ok().unwrap();
        assert!(matches!(other.read_consent(), ConsentState::Busy));
        assert_eq!(
            other.persist_consent(&enabled, false),
            ConsentPersistence::Busy
        );
        assert_eq!(publish(f.anchor()), Publication::ConsentBusy);
        assert!(!f.diagnostics().exists());
        drop(exclusive);

        let shared = first.lock(false).ok().unwrap();
        assert!(matches!(other.read_consent(), ConsentState::Enabled(_)));
        assert_eq!(
            other.persist_consent(&enabled, false),
            ConsentPersistence::Busy
        );
        assert_eq!(publish(f.anchor()), Publication::Published);
        drop(shared);
        assert_eq!(
            other.persist_consent(&enabled, false),
            ConsentPersistence::Saved
        );
    }

    #[test]
    fn malformed_or_unsafe_existing_consent_is_never_read_or_repaired() {
        let f = Lab::new();
        let anchor = f.anchor();
        let absent = revision(anchor.read_consent());
        let mut huge = YES.to_vec();
        huge.resize(MAX_CONSENT_BYTES + 1, b' ');
        for bad in [
            b"{" as &[u8],
            b"{}",
            b"[1,true]",
            b"true",
            br#"{"version":1.0,"enabled":true}"#,
            br#"{"version":2,"enabled":true}"#,
            br#"{"version":1,"enabled":"true"}"#,
            br#"{"version":1,"enabled":true,"extra":null}"#,
            br#"{"version":1,"enabled":false,"enabled":true}"#,
            br#"{"version":1,"version":1,"enabled":true}"#,
            &huge,
        ] {
            f.private(bad);
            assert!(matches!(anchor.read_consent(), ConsentState::Unavailable));
            assert_eq!(
                anchor.persist_consent(&absent, true),
                ConsentPersistence::Unavailable
            );
            assert_eq!(publish(f.anchor()), Publication::NotEnabled);
            assert_eq!(fs::read(&f.consent).unwrap(), bad);
            assert!(!f.diagnostics().exists());
        }
        f.private(YES);
        fs::set_permissions(&f.consent, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(matches!(anchor.read_consent(), ConsentState::Unavailable));
        assert_eq!(
            anchor.persist_consent(&absent, true),
            ConsentPersistence::Unavailable
        );
        assert_eq!(fs::metadata(&f.consent).unwrap().mode() & 0o7777, 0o644);

        let alternate = f.root.join("synthetic-target");
        fs::remove_file(&f.consent).unwrap();
        Lab::write_private(&alternate, YES);
        symlink(&alternate, &f.consent).unwrap();
        assert!(matches!(anchor.read_consent(), ConsentState::Unavailable));
        assert_eq!(
            anchor.persist_consent(&absent, true),
            ConsentPersistence::Unavailable
        );
        fs::remove_file(&f.consent).unwrap();
        fs::hard_link(&alternate, &f.consent).unwrap();
        assert!(matches!(anchor.read_consent(), ConsentState::Unavailable));
        assert_eq!(
            anchor.persist_consent(&absent, true),
            ConsentPersistence::Unavailable
        );
        fs::remove_file(&f.consent).unwrap();
        rustix::fs::mkfifoat(&anchor.root, CONSENT_FILE, MODE_FILE).unwrap();
        assert!(matches!(anchor.read_consent(), ConsentState::Unavailable));
        assert_eq!(
            anchor.persist_consent(&absent, true),
            ConsentPersistence::Unavailable
        );
        assert_eq!(fs::read(&alternate).unwrap(), YES);
        assert!(!f.diagnostics().exists());
    }

    #[test]
    fn same_uid_noncooperating_race_rechecks_target_and_never_removes_foreign_stage() {
        let f = Lab::new();
        let anchor = f.anchor();
        let lock = anchor.lock(true).ok().unwrap();
        let absent = ConsentEntry::read(&anchor.root).ok().unwrap();
        // Intentionally bypass the advisory lock, like an ordinary owner edit.
        assert_eq!(
            anchor.write_consent(&absent, true, || f.private(NO)),
            ConsentPersistence::Stale
        );
        assert_eq!(fs::read(&f.consent).unwrap(), NO);

        let present = ConsentEntry::read(&anchor.root).ok().unwrap();
        let concurrent = f.root.join("synthetic-replacement");
        Lab::write_private(&concurrent, NO);
        assert_eq!(
            anchor.write_consent(&present, true, || fs::rename(&concurrent, &f.consent)
                .unwrap()),
            ConsentPersistence::Stale
        );
        assert_eq!(fs::read(&f.consent).unwrap(), NO);
        assert!(!f.root.join(CONSENT_STAGE).exists());

        let present = ConsentEntry::read(&anchor.root).ok().unwrap();
        let stage = f.root.join(CONSENT_STAGE);
        assert_eq!(
            anchor.write_consent(&present, true, || fs::write(&stage, NO).unwrap()),
            ConsentPersistence::Unavailable
        );
        assert_eq!(fs::read(&f.consent).unwrap(), NO);
        assert!(!stage.exists());

        Lab::write_private(&stage, b"foreign staging sentinel");
        assert_eq!(
            anchor.write_consent(&present, true, || panic!(
                "an occupied stage must fail earlier"
            )),
            ConsentPersistence::Unavailable
        );
        assert_eq!(fs::read(&stage).unwrap(), b"foreign staging sentinel");
        assert_eq!(fs::read(&f.consent).unwrap(), NO);
        drop(lock);
    }
}
