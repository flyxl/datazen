//! Linux-only Native diagnostics publication. No tracing subscriber,
//! environment reads, settings writes, UI, or folder opener.
//! Publication requires affirmative opt-in read from the pinned default profile.
use datazen_ui_api::types::LogLevel;
use rustix::{
    fs::{fchmod, linkat, mkdirat, open, openat, AtFlags, Mode, OFlags, CWD},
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

const LEAF: &str = "diagnostics-v1";
const SLOTS: usize = 16;
const MAX_BYTES: usize = 4096;
const MAX_SETTINGS_BYTES: usize = 64 * 1024;
const OPT_IN_KEY: &str = "nativeStartupFileLogging";
const SETTINGS: &str = "settings.json";
const NOFOLLOW_PATH: OFlags = OFlags::PATH.union(OFlags::NOFOLLOW).union(OFlags::CLOEXEC);
const DIR_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);
const MODE_DIR: Mode = Mode::RUSR.union(Mode::WUSR).union(Mode::XUSR);
const MODE_FILE: Mode = Mode::RUSR.union(Mode::WUSR);

pub(crate) struct DefaultProfile<'a> {
    pub(crate) connections: &'a Path,
    /// Must be true whenever the override variable exists, even if empty.
    pub(crate) override_present: bool,
    pub(crate) xdg_data_home: Option<&'a OsStr>,
    pub(crate) home: Option<&'a OsStr>,
}

/// Fixed lifecycle facts only. No arbitrary messages, extra members or paths.
pub(crate) enum StartupEvent {
    OpeningProfile,
    TrayInitialized,
    GuiStarting,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Publication {
    NotEnabled,
    Filtered,
    UnverifiedProfile,
    Published,
    PublishedDurabilityUnknown,
    StorageFull,
    Unavailable,
}

fn wire(event: &StartupEvent) -> (&'static [u8], LogLevel) {
    match event {
        StartupEvent::OpeningProfile =>
            (b"{\"v\":1,\"event\":\"opening_profile\"}\n", LogLevel::Debug),
        StartupEvent::TrayInitialized =>
            (b"{\"v\":1,\"event\":\"tray_initialized\"}\n", LogLevel::Trace),
        StartupEvent::GuiStarting =>
            (b"{\"v\":1,\"event\":\"gui_starting\"}\n", LogLevel::Info),
    }
}

fn severity(level: LogLevel) -> u8 {
    match level {
        LogLevel::Trace => 0, LogLevel::Debug => 1, LogLevel::Info => 2,
        LogLevel::Warn => 3, LogLevel::Error => 4,
    }
}

fn verified_path(dir: &File, expected: &Path) -> bool {
    std::fs::read_link(fd_path(dir)).ok().as_deref() == Some(expected)
}

fn fd_path(file: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

fn private_dir(file: &File) -> bool {
    file.metadata().ok().is_some_and(|m|
        m.is_dir() && m.uid() == rustix::process::geteuid().as_raw() && m.mode() & 0o7777 == 0o700
    )
}

fn owned_profile_dir(file: &File) -> bool {
    file.metadata().ok().is_some_and(|m|
        m.is_dir() && m.uid() == rustix::process::geteuid().as_raw()
            && matches!(m.mode() & 0o7777, 0o700 | 0o755)
    )
}

fn private_regular(file: &File) -> bool {
    file.metadata().ok().is_some_and(|m| private_regular_metadata(&m))
}

fn private_regular_metadata(m: &Metadata) -> bool {
    m.is_file() && m.uid() == rustix::process::geteuid().as_raw()
        && m.mode() & 0o7777 == 0o600 && m.nlink() == 1
}

// A different local uid must not be able to rename any component we traverse.
// A sticky directory such as /tmp is acceptable only when its owner and the
// next directory's owner are trusted (the latter is checked on the next step,
// or by owned_profile_dir for the profile itself). Same-uid/root changes are not a
// security boundary; the publication uses retained descriptors, never a
// reopened destination path.
fn trusted_ancestor(dir: &File, euid: u32) -> bool {
    dir.metadata().ok().is_some_and(|meta|
        meta.is_dir() && (meta.uid() == 0 || meta.uid() == euid)
            && (meta.mode() & 0o022 == 0 || meta.mode() & 0o1000 != 0)
    )
}

fn profile_dir(profile: DefaultProfile<'_>) -> Option<(PathBuf, File)> {
    if profile.override_present {
        return None;
    }
    let base = profile.xdg_data_home.map(PathBuf::from).or_else(||
        profile.home.map(|home| PathBuf::from(home).join(".local/share"))
    )?;
    let expected = base.join("datazen-native");
    if !base.is_absolute() || profile.connections != expected.join("connections.json") {
        return None;
    }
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
    if !owned_profile_dir(&dir) || !verified_path(&dir, &expected) {
        return None;
    }
    // Only inspect metadata of the existing store, not its credential-bearing bytes.
    let store = File::from(openat(&dir, "connections.json", NOFOLLOW_PATH, Mode::empty()).ok()?);
    if !private_regular(&store) {
        return None;
    }
    Some((expected, dir))
}

// Both levels are JSON maps, not positional arrays. Avoid Value here: duplicate
// members would collapse and could make an ambiguous document opt in.
struct ConsentDocument {
    enabled: bool,
    level: LogLevel,
}
struct ConsentV1(bool);

impl<'de> Deserialize<'de> for ConsentDocument {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Document;
        impl<'de> Visitor<'de> for Document {
            type Value = ConsentDocument;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a settings object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut consent = None;
                let mut level = None;
                while let Some(name) = map.next_key::<String>()? {
                    if name == OPT_IN_KEY {
                        if consent.is_some() {
                            return Err(de::Error::duplicate_field(OPT_IN_KEY));
                        }
                        consent = Some(map.next_value::<ConsentV1>()?.0);
                    } else if name == "logLevel" {
                        if level.is_some() {
                            return Err(de::Error::duplicate_field("logLevel"));
                        }
                        // Match the existing persisted console default without
                        // consulting its independently-read snapshot or RUST_LOG.
                        let value = map.next_value::<serde_json::Value>()?;
                        level = Some(value.as_str().and_then(LogLevel::from_wire).unwrap_or(LogLevel::Info));
                    } else {
                        // Validate this value with the same parser as the
                        // ordinary settings document, then discard it. A
                        // skipped value would bypass Unicode, number-range
                        // and nesting checks in serde_json's ignore path.
                        drop(map.next_value::<serde_json::Value>()?);
                    }
                }
                Ok(ConsentDocument { enabled: consent == Some(true), level: level.unwrap_or(LogLevel::Info) })
            }
        }
        d.deserialize_map(Document)
    }
}

impl<'de> Deserialize<'de> for ConsentV1 {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct OptIn;
        impl<'de> Visitor<'de> for OptIn {
            type Value = ConsentV1;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a versioned startup diagnostics opt-in")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let (mut version, mut enabled) = (None, None);
                while let Some(name) = map.next_key::<String>()? {
                    match name.as_str() {
                        "version" if version.is_none() => version = Some(map.next_value::<u32>()?),
                        "enabled" if enabled.is_none() => enabled = Some(map.next_value::<bool>()?),
                        _ => return Err(de::Error::custom("invalid startup diagnostics opt-in")),
                    }
                }
                Ok(ConsentV1(version == Some(1) && enabled == Some(true)))
            }
        }
        d.deserialize_map(OptIn)
    }
}

#[derive(Eq, PartialEq)]
struct SettingsIdentity {
    object: (u64, u64),
    mode: u32,
    len: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

impl SettingsIdentity {
    fn snapshot(m: Metadata) -> Self {
        Self { object: (m.dev(), m.ino()), mode: m.mode(), len: m.len(),
            modified: (m.mtime(), m.mtime_nsec()), changed: (m.ctime(), m.ctime_nsec()) }
    }
}

fn settings_identity(m: Metadata) -> Option<SettingsIdentity> {
    if !m.is_file() || m.uid() != rustix::process::geteuid().as_raw() || m.nlink() != 1
        || m.mode() & 0o7022 != 0 || m.len() == 0 || m.len() > MAX_SETTINGS_BYTES as u64
    {
        return None;
    }
    Some(SettingsIdentity::snapshot(m))
}

struct SavedConsent {
    // Retaining this fd prevents inode reuse from authenticating another file.
    pinned: File,
    identity: SettingsIdentity,
    root_identity: (u64, u64),
    level: LogLevel,
}

fn pinned_settings(root: &File) -> Option<File> {
    Some(File::from(openat(root, SETTINGS, NOFOLLOW_PATH, Mode::empty()).ok()?))
}

impl SavedConsent {
    fn read(root: &File) -> Option<Self> {
        let root_metadata = root.metadata().ok()?;
        let root_identity = (root_metadata.dev(), root_metadata.ino());
        let pinned = pinned_settings(root)?;
        let identity = settings_identity(pinned.metadata().ok()?)?;
        // Reopen only the already authenticated regular inode, never the
        // settings pathname. A substituted FIFO/device is not opened for I/O.
        let mut readable = File::from(open(fd_path(&pinned),
            OFlags::RDONLY | OFlags::NOATIME | OFlags::NONBLOCK | OFlags::CLOEXEC, Mode::empty()).ok()?);
        if settings_identity(readable.metadata().ok()?)? != identity {
            return None;
        }
        let mut bytes = Vec::with_capacity(identity.len as usize);
        (&mut readable).take(MAX_SETTINGS_BYTES as u64 + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() as u64 != identity.len
            || settings_identity(readable.metadata().ok()?)? != identity
        {
            return None;
        }
        let document = serde_json::from_str::<ConsentDocument>(std::str::from_utf8(&bytes).ok()?).ok()?;
        if !document.enabled {
            return None;
        }
        let consent = Self { pinned, identity, root_identity, level: document.level };
        consent.is_current(root).then_some(consent)
    }

    fn is_current(&self, root: &File) -> bool {
        // A stable snapshot, not a durable lock against a concurrent same-uid
        // editor. Revalidate immediately before creating output and linking.
        root.metadata().ok().is_some_and(|m| (m.dev(), m.ino()) == self.root_identity)
            && self.pinned.metadata().ok().and_then(settings_identity).as_ref() == Some(&self.identity)
            && pinned_settings(root).and_then(|current| settings_identity(current.metadata().ok()?))
                .as_ref() == Some(&self.identity)
    }
}

fn slot(dir: &File, name: &str) -> Result<bool, ()> {
    match openat(dir, name, OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::empty()) {
        Err(Errno::NOENT) => Ok(false),
        Ok(fd) => {
            let file = File::from(fd);
            if !private_regular(&file) || file.metadata().map_err(|_| ())?.len() > MAX_BYTES as u64 {
                return Err(());
            }
            Ok(true)
        }
        Err(_) => Err(()),
    }
}

fn owned_location(root: &File, root_path: &Path, dir: &File, dir_path: &Path) -> bool {
    owned_profile_dir(root) && private_dir(dir) && verified_path(root, root_path)
        && verified_path(dir, dir_path)
}

#[cfg(test)]
fn write_at(root: &File, root_path: &Path, consent: &SavedConsent, bytes: &[u8]) -> Result<Publication, ()> {
    write_at_checked(root, root_path, consent, bytes, || true)
}

fn write_at_checked(
    root: &File, root_path: &Path, consent: &SavedConsent, bytes: &[u8],
    still_accepted: impl Fn() -> bool,
) -> Result<Publication, ()> {
    if bytes.is_empty() || bytes.len() > MAX_BYTES || !owned_profile_dir(root)
        || !verified_path(root, root_path)
    {
        return Err(());
    }
    if !still_accepted() {
        return Ok(Publication::UnverifiedProfile);
    }
    if !consent.is_current(root) {
        return Ok(Publication::NotEnabled);
    }
    match mkdirat(root, LEAF, MODE_DIR) {
        Ok(()) | Err(Errno::EXIST) => {}
        Err(_) => return Err(()),
    }
    let dir_path = root_path.join(LEAF);
    let dir = File::from(openat(root, LEAF, DIR_FLAGS, Mode::empty()).map_err(|_| ())?);
    if !owned_location(root, root_path, &dir, &dir_path) {
        return Err(());
    }

    // Inspect just the reserved namespace: no listing, deletion or overwrite.
    let mut empty = [false; SLOTS];
    for (index, vacant) in empty.iter_mut().enumerate() {
        *vacant = !slot(&dir, &format!("startup-{index:02}.jsonl"))?;
    }
    if !empty.iter().any(|empty| *empty) {
        return Ok(Publication::StorageFull);
    }
    // O_TMPFILE is required. A filesystem lacking it refuses the write; no
    // named temporary fallback or broad permissions. Publication is anchored
    // to the same verified directory, not to a newly resolved pathname.
    let mut staged = File::from(openat(&dir, ".", OFlags::WRONLY | OFlags::TMPFILE
        | OFlags::CLOEXEC, MODE_FILE).map_err(|_| ())?);
    fchmod(&staged, MODE_FILE).map_err(|_| ())?;
    staged.write_all(bytes).and_then(|_| staged.sync_all()).map_err(|_| ())?;
    for (index, vacant) in empty.into_iter().enumerate() {
        if !vacant {
            continue;
        }
        if !owned_location(root, root_path, &dir, &dir_path) {
            return Err(());
        }
        if !still_accepted() {
            return Ok(Publication::UnverifiedProfile);
        }
        if !consent.is_current(root) {
            return Ok(Publication::NotEnabled);
        }
        let name = format!("startup-{index:02}.jsonl");
        match linkat(CWD, fd_path(&staged), &dir, name.as_str(), AtFlags::SYMLINK_FOLLOW) {
            Ok(()) => return Ok(if dir.sync_all().is_ok() && root.sync_all().is_ok() {
                Publication::Published
            } else {
                Publication::PublishedDurabilityUnknown
            }),
            Err(Errno::EXIST) if slot(&dir, &name)? => continue,
            _ => return Err(()),
        }
    }
    Ok(Publication::StorageFull)
}

// Bracket the app's existing repository open with the same anchored store.
// The repository's normal path-based parser is unchanged. A different uid
// cannot replace a component in verified ancestry; there is no cross-process
// lock against deliberate concurrent changes by the owner/root.
pub(crate) struct ProfileAnchor {
    path: PathBuf,
    root: File,
    store: File,
    store_identity: SettingsIdentity,
}

impl ProfileAnchor {
    pub(crate) fn capture(profile: DefaultProfile<'_>) -> Option<Self> {
        let (path, root) = profile_dir(profile)?;
        let store = Self::store(&root)?;
        let store_identity = Self::store_identity(&store)?;
        let proof = Self { path, root, store, store_identity };
        proof.is_current().then_some(proof)
    }

    fn store(root: &File) -> Option<File> {
        Some(File::from(openat(root, "connections.json", NOFOLLOW_PATH, Mode::empty()).ok()?))
    }

    fn store_identity(file: &File) -> Option<SettingsIdentity> {
        let metadata = file.metadata().ok()?;
        private_regular_metadata(&metadata).then(|| SettingsIdentity::snapshot(metadata))
    }

    fn is_current(&self) -> bool {
        owned_profile_dir(&self.root) && verified_path(&self.root, &self.path)
            && Self::store_identity(&self.store).as_ref() == Some(&self.store_identity)
            && Self::store(&self.root).and_then(|file| Self::store_identity(&file)).as_ref()
                == Some(&self.store_identity)
    }

    /// Call only after the ordinary GUI has successfully opened its repository.
    /// At most three fixed events per launch; no writable handle is returned.
    pub(crate) fn publish_after_open(self, events: [Option<StartupEvent>; 3]) -> Publication {
        if !self.is_current() {
            return Publication::UnverifiedProfile;
        }
        let Some(consent) = SavedConsent::read(&self.root) else {
            return Publication::NotEnabled;
        };
        let bytes = event_bytes(consent.level, events);
        if bytes.is_empty() {
            return Publication::Filtered;
        }
        write_at_checked(&self.root, &self.path, &consent, &bytes, || self.is_current())
            .unwrap_or(Publication::Unavailable)
    }
}

#[cfg(test)]
pub(crate) fn publish(
    profile: DefaultProfile<'_>, level: LogLevel,
    events: [Option<StartupEvent>; 3],
) -> Publication {
    let Some((path, root)) = profile_dir(profile) else { return Publication::Unavailable; };
    let Some(consent) = SavedConsent::read(&root) else {
        return Publication::NotEnabled;
    };
    let bytes = event_bytes(level, events);
    if bytes.is_empty() {
        return Publication::Filtered;
    }
    write_at(&root, &path, &consent, &bytes).unwrap_or(Publication::Unavailable)
}

fn event_bytes(level: LogLevel, events: [Option<StartupEvent>; 3]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for event in events.iter().flatten() {
        let (line, event_level) = wire(event);
        if severity(event_level) >= severity(level) {
            bytes.extend_from_slice(line);
        }
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::{symlink, PermissionsExt}};

    const YES: &[u8] = br#"{"nativeStartupFileLogging":{"version":1,"enabled":true},"synthetic_unrelated":"not a log event"}"#;
    const NO: &[u8] = br#"{"nativeStartupFileLogging":{"version":1,"enabled":false}}"#;

    struct Lab {
        _work: tempfile::TempDir,
        base: PathBuf,
        root: PathBuf,
        store: PathBuf,
        settings: PathBuf,
    }

    impl Lab {
        fn new() -> Self {
            let work = tempfile::tempdir().unwrap();
            let base = work.path().canonicalize().unwrap();
            let root = base.join("datazen-native");
            fs::create_dir(&root).unwrap();
            fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
            let store = root.join("connections.json");
            fs::write(&store, b"synthetic sentinel bytes").unwrap();
            fs::set_permissions(&store, fs::Permissions::from_mode(0o600)).unwrap();
            let settings = root.join(SETTINGS);
            fs::write(&settings, YES).unwrap();
            fs::set_permissions(&settings, fs::Permissions::from_mode(0o644)).unwrap();
            Self { _work: work, base, root, store, settings }
        }
        fn profile(&self) -> DefaultProfile<'_> {
            DefaultProfile { connections: &self.store, override_present: false,
                xdg_data_home: Some(self.base.as_os_str()), home: None }
        }
        fn publish(&self) -> Publication {
            publish(self.profile(), LogLevel::Info,
                [Some(StartupEvent::GuiStarting), None, None])
        }
        fn diagnostics(&self) -> PathBuf { self.root.join(LEAF) }
    }

    #[test]
    fn never_activates_without_opt_in_or_creates_a_profile() {
        let lab = Lab::new();
        fs::remove_file(&lab.settings).unwrap();
        assert_eq!(lab.publish(), Publication::NotEnabled);
        assert!(!lab.diagnostics().exists());
        fs::write(&lab.settings, YES).unwrap();
        assert_eq!(publish(lab.profile(), LogLevel::Warn,
            [Some(StartupEvent::GuiStarting), None, None]), Publication::Filtered);
        let mut profile = lab.profile(); profile.override_present = true;
        assert_eq!(publish(profile, LogLevel::Trace,
            [Some(StartupEvent::GuiStarting), None, None]), Publication::Unavailable);
        assert!(!lab.diagnostics().exists());
        fs::remove_file(&lab.settings).unwrap();
        fs::remove_file(&lab.store).unwrap();
        fs::remove_dir(&lab.root).unwrap();
        assert_eq!(lab.publish(), Publication::Unavailable);
        assert!(!lab.root.exists());
    }

    #[test]
    fn explicit_versioned_true_only_and_duplicate_or_malformed_documents_fail_closed() {
        let lab = Lab::new();
        let reject: &[&[u8]] = &[
            NO, b"", b"null", b"{}", b"[]", b"{", b"not JSON",
            br#"{"nativeStartupFileLogging":true}"#,
            br#"{"nativeStartupFileLogging":[1,true]}"#,
            br#"{"nativeStartupFileLogging":{"version":1,"enabled":"true"}}"#,
            br#"{"nativeStartupFileLogging":{"version":1,"enabled":1}}"#,
            br#"{"nativeStartupFileLogging":{"enabled":true}}"#,
            br#"{"nativeStartupFileLogging":{"version":1}}"#,
            br#"{"nativeStartupFileLogging":{"version":2,"enabled":true}}"#,
            br#"{"nativeStartupFileLogging":{"version":1.0,"enabled":true}}"#,
            br#"{"nativeStartupFileLogging":{"version":1,"enabled":true,"extra":true}}"#,
            br#"{"nativeStartupFileLogging":{"version":1,"version":1,"enabled":true}}"#,
            br#"{"nativeStartupFileLogging":{"version":1,"enabled":false,"enabled":true}}"#,
            br#"{"nativeStartupFileLogging":{"version":1,"enabled":true},"nativeStartupFileLogging":{"version":1,"enabled":true}}"#,
            br#"{"nativeStartupFileLogging":{"version":1,"enabled":false},"nativeStartupFileLoggin\u0067":{"version":1,"enabled":true}}"#,
            br#"{"nativeStartupFileLogging":{"version":1,"enabled":true},"unrelated":[1,]}"#,
            br#"{"nativeStartupFileLogging":{"version":1,"enabled":true}} {}"#,
            b"{\"nativeStartupFileLogging\":{\"version\":1,\"enabled\":true},\"unrelated\":\"\xff\"}",
        ];
        for (case, input) in reject.iter().enumerate() {
            fs::write(&lab.settings, input).unwrap();
            assert_eq!(lab.publish(), Publication::NotEnabled, "rejected corpus index {case}");
            assert!(!lab.diagnostics().exists());
            assert_eq!(fs::read(&lab.settings).unwrap(), *input);
        }
        let mut full = YES.to_vec();
        full.resize(MAX_SETTINGS_BYTES + 1, b' ');
        fs::write(&lab.settings, &full).unwrap();
        assert_eq!(lab.publish(), Publication::NotEnabled);
        assert!(!lab.diagnostics().exists());
        full.pop();
        fs::write(&lab.settings, &full).unwrap();
        assert_eq!(lab.publish(), Publication::Published);
        assert_eq!(fs::read(&lab.settings).unwrap(), full);
        assert_eq!(fs::read(lab.diagnostics().join("startup-00.jsonl")).unwrap(),
            b"{\"v\":1,\"event\":\"gui_starting\"}\n");
    }

    #[test]
    fn malformed_unrelated_values_fail_closed_like_the_normal_settings_reader() {
        let lab = Lab::new();
        let incomplete_surrogate = br#"{"nativeStartupFileLogging":{"version":1,"enabled":true},"unrelated":{"label":"\ud800"}}"#.to_vec();
        let out_of_range = br#"{"nativeStartupFileLogging":{"version":1,"enabled":true},"unrelated":[1e400]}"#.to_vec();
        let mut excessive_nesting =
            br#"{"nativeStartupFileLogging":{"version":1,"enabled":true},"unrelated":"#.to_vec();
        excessive_nesting.extend(std::iter::repeat_n(b'[', 160));
        excessive_nesting.push(b'0');
        excessive_nesting.extend(std::iter::repeat_n(b']', 160));
        excessive_nesting.push(b'}');

        for (case, input) in [incomplete_surrogate, out_of_range, excessive_nesting].iter().enumerate() {
            assert!(serde_json::from_slice::<serde_json::Value>(input).is_err(), "normal settings rejects case {case}");
            fs::write(&lab.settings, input).unwrap();
            assert_eq!(lab.publish(), Publication::NotEnabled, "consent rejects case {case}");
            assert!(!lab.diagnostics().exists());
            assert_eq!(fs::read(&lab.settings).unwrap(), *input);
        }

        let valid = br#"{"nativeStartupFileLogging":{"version":1,"enabled":true},"unrelated":{"label":"\ud83d\ude80","nested":[[1e40]]}}"#;
        assert!(serde_json::from_slice::<serde_json::Value>(valid).is_ok());
        fs::write(&lab.settings, valid).unwrap();
        assert_eq!(lab.publish(), Publication::Published);
        assert_eq!(fs::read(lab.diagnostics().join("startup-00.jsonl")).unwrap(),
            b"{\"v\":1,\"event\":\"gui_starting\"}\n");
    }

    #[test]
    fn settings_scope_never_uses_links_nonregular_or_other_writable_files() {
        let lab = Lab::new();
        let alternate = lab.base.join("outside-settings.json");
        fs::rename(&lab.settings, &alternate).unwrap();
        symlink(&alternate, &lab.settings).unwrap();
        assert_eq!(lab.publish(), Publication::NotEnabled);
        fs::remove_file(&lab.settings).unwrap();
        fs::hard_link(&alternate, &lab.settings).unwrap();
        assert_eq!(lab.publish(), Publication::NotEnabled);
        fs::remove_file(&lab.settings).unwrap();
        let (_path, root) = profile_dir(lab.profile()).unwrap();
        rustix::fs::mkfifoat(&root, SETTINGS, MODE_FILE).unwrap();
        assert_eq!(lab.publish(), Publication::NotEnabled);
        fs::remove_file(&lab.settings).unwrap();
        fs::create_dir(&lab.settings).unwrap();
        assert_eq!(lab.publish(), Publication::NotEnabled);
        fs::remove_dir(&lab.settings).unwrap();
        fs::rename(&alternate, &lab.settings).unwrap();
        for weak in [0o622, 0o664, 0o4644] {
            fs::set_permissions(&lab.settings, fs::Permissions::from_mode(weak)).unwrap();
            assert_eq!(lab.publish(), Publication::NotEnabled);
            assert_eq!(fs::metadata(&lab.settings).unwrap().mode() & 0o7777, weak);
        }
        assert!(!lab.diagnostics().exists());
        assert_eq!(fs::read(&lab.settings).unwrap(), YES);
    }

    #[test]
    fn stale_or_different_consent_never_creates_diagnostics() {
        let lab = Lab::new();
        let (path, root) = profile_dir(lab.profile()).unwrap();
        let proof = SavedConsent::read(&root).unwrap();
        let another = Lab::new();
        let (other_path, other) = profile_dir(another.profile()).unwrap();
        assert_eq!(write_at(&other, &other_path, &proof, b"synthetic"), Ok(Publication::NotEnabled));
        assert!(!another.diagnostics().exists());
        fs::write(&lab.settings, NO).unwrap();
        assert_eq!(write_at(&root, &path, &proof, b"synthetic"), Ok(Publication::NotEnabled));
        fs::write(&lab.settings, YES).unwrap();
        let current = SavedConsent::read(&root).unwrap();
        let replacement = lab.root.join("replacement.json");
        fs::write(&replacement, YES).unwrap();
        fs::rename(&replacement, &lab.settings).unwrap();
        assert_eq!(write_at(&root, &path, &current, b"synthetic"), Ok(Publication::NotEnabled));
        assert!(!lab.diagnostics().exists());
        assert_eq!(lab.publish(), Publication::Published);
    }

    #[test]
    fn published_events_are_exact_private_and_bounded_without_overwrite() {
        let lab = Lab::new();
        assert_eq!(publish(lab.profile(), LogLevel::Debug,
            [Some(StartupEvent::OpeningProfile), Some(StartupEvent::TrayInitialized), Some(StartupEvent::GuiStarting)]),
            Publication::Published);
        let first = lab.diagnostics().join("startup-00.jsonl");
        let exact = b"{\"v\":1,\"event\":\"opening_profile\"}\n{\"v\":1,\"event\":\"gui_starting\"}\n";
        assert_eq!(fs::read(&first).unwrap(), exact);
        assert_eq!(fs::metadata(&first).unwrap().mode() & 0o7777, 0o600);
        assert_eq!(fs::metadata(lab.diagnostics()).unwrap().mode() & 0o7777, 0o700);
        for _ in 1..SLOTS { assert_eq!(lab.publish(), Publication::Published); }
        assert_eq!(lab.publish(), Publication::StorageFull);
        assert_eq!(fs::read_dir(lab.diagnostics()).unwrap().count(), SLOTS);
        assert_eq!(fs::read(&first).unwrap(), exact);
        assert_eq!(fs::read(&lab.store).unwrap(), b"synthetic sentinel bytes");
    }

    #[test]
    fn refuses_a_displaced_profile_descriptor_and_never_touches_its_replacement() {
        let lab = Lab::new();
        let (path, anchored) = profile_dir(lab.profile()).unwrap();
        let proof = SavedConsent::read(&anchored).unwrap();
        let moved = lab.base.join("moved-owner");
        fs::rename(&lab.root, &moved).unwrap();
        fs::create_dir(&lab.root).unwrap();
        fs::set_permissions(&lab.root, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(write_at(&anchored, &path, &proof, b"synthetic"), Err(()));
        assert!(!lab.diagnostics().exists());
        assert!(!moved.join(LEAF).exists());
    }

    #[test]
    fn refuses_nonsticky_writable_ancestor_but_accepts_sticky_trusted_parent() {
        let lab = Lab::new();
        for unsafe_mode in [0o770, 0o707] {
            fs::set_permissions(&lab.base, fs::Permissions::from_mode(unsafe_mode)).unwrap();
            assert_eq!(lab.publish(), Publication::Unavailable);
            assert!(!lab.diagnostics().exists());
        }
        fs::set_permissions(&lab.base, fs::Permissions::from_mode(0o1777)).unwrap();
        assert_eq!(lab.publish(), Publication::Published);
        assert_eq!(fs::metadata(&lab.base).unwrap().mode() & 0o7777, 0o1777);
    }

    #[test]
    fn accepts_owned_0755_profile_without_mutating_parent_or_relaxing_child() {
        let lab = Lab::new();
        fs::set_permissions(&lab.root, fs::Permissions::from_mode(0o755)).unwrap();
        let original = fs::metadata(&lab.root).unwrap();
        // Default Linux relatime would update an intentionally old atime.
        File::open(&lab.settings).unwrap().set_times(std::fs::FileTimes::new()
            .set_accessed(std::time::UNIX_EPOCH + std::time::Duration::from_secs(10))).unwrap();
        let original_settings = fs::metadata(&lab.settings).unwrap();
        assert_eq!(lab.publish(), Publication::Published);
        let after = fs::metadata(&lab.root).unwrap();
        assert_eq!((after.dev(), after.ino(), after.uid(), after.mode()),
            (original.dev(), original.ino(), original.uid(), original.mode()));
        let after_settings = fs::metadata(&lab.settings).unwrap();
        assert_eq!((after_settings.atime(), after_settings.atime_nsec(), after_settings.mode()),
            (original_settings.atime(), original_settings.atime_nsec(), original_settings.mode()));
        assert_eq!(fs::metadata(lab.diagnostics()).unwrap().mode() & 0o7777, 0o700);
        assert_eq!(fs::metadata(lab.diagnostics().join("startup-00.jsonl")).unwrap().mode() & 0o7777, 0o600);
    }

    #[test]
    fn rejects_missing_symlinked_hardlinked_and_weak_connection_stores() {
        let lab = Lab::new();
        let regular = lab.base.join("synthetic-target");
        fs::rename(&lab.store, &regular).unwrap();
        assert_eq!(lab.publish(), Publication::Unavailable);
        symlink(&regular, &lab.store).unwrap();
        assert_eq!(lab.publish(), Publication::Unavailable);
        fs::remove_file(&lab.store).unwrap();
        fs::hard_link(&regular, &lab.store).unwrap();
        assert_eq!(lab.publish(), Publication::Unavailable);
        fs::remove_file(&lab.store).unwrap();
        fs::rename(&regular, &lab.store).unwrap();
        fs::set_permissions(&lab.store, fs::Permissions::from_mode(0o640)).unwrap();
        assert_eq!(lab.publish(), Publication::Unavailable);
        assert!(!lab.diagnostics().exists());
        assert_eq!(fs::read(&lab.store).unwrap(), b"synthetic sentinel bytes");
    }

    #[test]
    fn concurrent_writers_fill_only_reserved_slots_and_never_replace_records() {
        let lab = Lab::new();
        assert_eq!(lab.publish(), Publication::Published);
        let first = lab.diagnostics().join("startup-00.jsonl");
        let identity = fs::metadata(&first).unwrap().ino();
        let workers = SLOTS * 2;
        let ready = std::sync::Barrier::new(workers);
        let outcomes = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..workers).map(|_| {
                scope.spawn(|| {
                    ready.wait();
                    lab.publish()
                })
            }).collect();
            threads.into_iter().map(|t| t.join().unwrap()).collect::<Vec<_>>()
        });
        assert_eq!(outcomes.iter().filter(|&&p| p == Publication::Published).count(), SLOTS - 1);
        assert_eq!(outcomes.iter().filter(|&&p| p == Publication::StorageFull).count(),
            workers - (SLOTS - 1));
        let all = fs::read_dir(lab.diagnostics()).unwrap().collect::<Result<Vec<_>, _>>().unwrap();
        assert_eq!(all.len(), SLOTS);
        assert_eq!(fs::metadata(&first).unwrap().ino(), identity);
        for index in 0..SLOTS {
            let path = lab.diagnostics().join(format!("startup-{index:02}.jsonl"));
            assert_eq!(fs::read(&path).unwrap(), b"{\"v\":1,\"event\":\"gui_starting\"}\n");
            let meta = fs::symlink_metadata(path).unwrap();
            assert_eq!(meta.mode() & 0o7777, 0o600);
            assert_eq!(meta.nlink(), 1);
        }
    }

    #[test]
    fn refuses_aliases_weak_modes_and_hardlinked_slots() {
        let lab = Lab::new();
        let outside = lab.base.join("outside");
        fs::create_dir(&outside).unwrap();
        let victim = outside.join("victim");
        fs::write(&victim, b"unchanged").unwrap();
        fs::set_permissions(&victim, fs::Permissions::from_mode(0o600)).unwrap();
        let alias = lab.base.join("alias");
        symlink(&lab.base, &alias).unwrap();
        let alias_store = alias.join("datazen-native/connections.json");
        let profile = DefaultProfile { connections: &alias_store, override_present: false,
            xdg_data_home: Some(alias.as_os_str()), home: None };
        assert_eq!(publish(profile, LogLevel::Info,
            [Some(StartupEvent::GuiStarting), None, None]), Publication::Unavailable);
        fs::set_permissions(&lab.root, fs::Permissions::from_mode(0o775)).unwrap();
        assert_eq!(lab.publish(), Publication::Unavailable);
        fs::set_permissions(&lab.root, fs::Permissions::from_mode(0o700)).unwrap();
        symlink(&outside, lab.diagnostics()).unwrap();
        assert_eq!(lab.publish(), Publication::Unavailable);
        fs::remove_file(lab.diagnostics()).unwrap();
        fs::create_dir(lab.diagnostics()).unwrap();
        fs::set_permissions(lab.diagnostics(), fs::Permissions::from_mode(0o700)).unwrap();
        let slot = lab.diagnostics().join("startup-00.jsonl");
        symlink(&victim, &slot).unwrap();
        assert_eq!(lab.publish(), Publication::Unavailable);
        fs::remove_file(&slot).unwrap();
        fs::hard_link(&victim, &slot).unwrap();
        assert_eq!(lab.publish(), Publication::Unavailable);
        assert_eq!(fs::read(&victim).unwrap(), b"unchanged");
        assert_eq!(fs::read_dir(lab.diagnostics()).unwrap().count(), 1);
        fs::remove_file(&slot).unwrap();
        fs::write(&slot, vec![b'x'; MAX_BYTES + 1]).unwrap();
        fs::set_permissions(&slot, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(lab.publish(), Publication::Unavailable);
        assert_eq!(fs::metadata(&slot).unwrap().len(), (MAX_BYTES + 1) as u64);
    }
}
