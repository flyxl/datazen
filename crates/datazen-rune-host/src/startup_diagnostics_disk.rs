//! Dormant Linux-only Native diagnostics publication. No tracing subscriber,
//! environment reads, startup hook, settings field, UI, or folder opener.
//! A caller must separately prove affirmative saved opt-in from its trusted profile.
use datazen_ui_api::types::LogLevel;
use rustix::{
    fs::{fchmod, linkat, mkdirat, open, openat, AtFlags, Mode, OFlags, CWD},
    io::Errno,
};
use std::{
    ffi::OsStr,
    fs::File,
    io::Write,
    os::{fd::AsRawFd, unix::fs::MetadataExt},
    path::{Component, Path, PathBuf},
};

const LEAF: &str = "diagnostics-v1";
const SLOTS: usize = 16;
const MAX_BYTES: usize = 4096;
const DIR_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);
const MODE_DIR: Mode = Mode::RUSR.union(Mode::WUSR).union(Mode::XUSR);
const MODE_FILE: Mode = Mode::RUSR.union(Mode::WUSR);

/// Carried from the trusted settings read by a future host caller, never from a
/// UI draft or an environment override. This module has no read/write setting.
pub(crate) enum PersistedOptIn {
    Disabled,
    Enabled,
}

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

fn private_regular(file: &File) -> bool {
    file.metadata().ok().is_some_and(|m|
        m.is_file() && m.uid() == rustix::process::geteuid().as_raw()
            && m.mode() & 0o7777 == 0o600 && m.nlink() == 1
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
    for component in expected.components() {
        match component {
            Component::RootDir => {}
            Component::Normal(name) =>
                dir = File::from(openat(&dir, name, DIR_FLAGS, Mode::empty()).ok()?),
            _ => return None,
        }
    }
    if !private_dir(&dir) || !verified_path(&dir, &expected) {
        return None;
    }
    // Only inspect metadata of the existing store, not its credential-bearing bytes.
    let store = File::from(openat(&dir, "connections.json",
        OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::empty()).ok()?);
    if !private_regular(&store) {
        return None;
    }
    Some((expected, dir))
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
    private_dir(root) && private_dir(dir) && verified_path(root, root_path)
        && verified_path(dir, dir_path)
}

fn write_at(root: &File, root_path: &Path, bytes: &[u8]) -> Result<Publication, ()> {
    if bytes.is_empty() || bytes.len() > MAX_BYTES || !private_dir(root)
        || !verified_path(root, root_path)
    {
        return Err(());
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

/// At most three fixed events per launch. On return no writable handle remains.
pub(crate) fn publish(
    opt_in: PersistedOptIn, profile: DefaultProfile<'_>, level: LogLevel,
    events: [Option<StartupEvent>; 3],
) -> Publication {
    if matches!(opt_in, PersistedOptIn::Disabled) {
        return Publication::NotEnabled;
    }
    let mut bytes = Vec::new();
    for event in events.iter().flatten() {
        let (line, event_level) = wire(event);
        if severity(event_level) >= severity(level) {
            bytes.extend_from_slice(line);
        }
    }
    if bytes.is_empty() {
        return Publication::Filtered;
    }
    let Some((path, root)) = profile_dir(profile) else { return Publication::Unavailable; };
    write_at(&root, &path, &bytes).unwrap_or(Publication::Unavailable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::{symlink, PermissionsExt}};

    struct Lab {
        _work: tempfile::TempDir,
        base: PathBuf,
        root: PathBuf,
        store: PathBuf,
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
            Self { _work: work, base, root, store }
        }
        fn profile(&self) -> DefaultProfile<'_> {
            DefaultProfile { connections: &self.store, override_present: false,
                xdg_data_home: Some(self.base.as_os_str()), home: None }
        }
        fn publish(&self) -> Publication {
            publish(PersistedOptIn::Enabled, self.profile(), LogLevel::Info,
                [Some(StartupEvent::GuiStarting), None, None])
        }
        fn diagnostics(&self) -> PathBuf { self.root.join(LEAF) }
    }

    #[test]
    fn never_activates_without_opt_in_or_creates_a_profile() {
        let lab = Lab::new();
        assert_eq!(publish(PersistedOptIn::Disabled, lab.profile(), LogLevel::Trace,
            [Some(StartupEvent::GuiStarting), None, None]), Publication::NotEnabled);
        assert_eq!(publish(PersistedOptIn::Enabled, lab.profile(), LogLevel::Warn,
            [Some(StartupEvent::GuiStarting), None, None]), Publication::Filtered);
        let mut profile = lab.profile(); profile.override_present = true;
        assert_eq!(publish(PersistedOptIn::Enabled, profile, LogLevel::Trace,
            [Some(StartupEvent::GuiStarting), None, None]), Publication::Unavailable);
        assert!(!lab.diagnostics().exists());
        fs::remove_file(&lab.store).unwrap();
        fs::remove_dir(&lab.root).unwrap();
        assert_eq!(lab.publish(), Publication::Unavailable);
        assert!(!lab.root.exists());
    }

    #[test]
    fn published_events_are_exact_private_and_bounded_without_overwrite() {
        let lab = Lab::new();
        assert_eq!(publish(PersistedOptIn::Enabled, lab.profile(), LogLevel::Debug,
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
        let moved = lab.base.join("moved-owner");
        fs::rename(&lab.root, &moved).unwrap();
        fs::create_dir(&lab.root).unwrap();
        fs::set_permissions(&lab.root, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(write_at(&anchored, &path, b"synthetic"), Err(()));
        assert!(!lab.diagnostics().exists());
        assert!(!moved.join(LEAF).exists());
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
        assert_eq!(publish(PersistedOptIn::Enabled, profile, LogLevel::Info,
            [Some(StartupEvent::GuiStarting), None, None]), Publication::Unavailable);
        fs::set_permissions(&lab.root, fs::Permissions::from_mode(0o755)).unwrap();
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
