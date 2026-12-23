//! Linux-only Native diagnostics publication. No tracing subscriber,
//! environment reads, settings writes, UI, or folder opener.
//! Publication requires affirmative opt-in read from the pinned default profile.
use super::{
    fd_path, owned_profile_dir, private_regular, read_regular, verified_path, ConsentEntry,
    LockFailure, ProfileAnchor, SavedConsent, DIR_FLAGS, MODE_FILE,
};
use datazen_ui_api::types::LogLevel;
use rustix::{
    fs::{fchmod, linkat, mkdirat, openat, AtFlags, Mode, OFlags, CWD},
    io::Errno,
};
use std::{fs::File, io::Write, os::unix::fs::MetadataExt, path::Path};

const LEAF: &str = "diagnostics-v1";
const SLOTS: usize = 16;
const MAX_BYTES: usize = 4096;
const MAX_SETTINGS_BYTES: usize = 64 * 1024;
const SETTINGS: &str = "settings.json";
const MODE_DIR: Mode = Mode::RUSR.union(Mode::WUSR).union(Mode::XUSR);

/// Fixed lifecycle facts only. No arbitrary messages, extra members or paths.
pub enum StartupEvent {
    OpeningProfile,
    TrayInitialized,
    GuiStarting,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Publication {
    NotEnabled,
    Filtered,
    UnverifiedProfile,
    ConsentBusy,
    Published,
    PublishedDurabilityUnknown,
    StorageFull,
    Unavailable,
}

fn wire(event: &StartupEvent) -> (&'static [u8], LogLevel) {
    match event {
        StartupEvent::OpeningProfile => (
            b"{\"v\":1,\"event\":\"opening_profile\"}\n",
            LogLevel::Debug,
        ),
        StartupEvent::TrayInitialized => (
            b"{\"v\":1,\"event\":\"tray_initialized\"}\n",
            LogLevel::Trace,
        ),
        StartupEvent::GuiStarting => (b"{\"v\":1,\"event\":\"gui_starting\"}\n", LogLevel::Info),
    }
}

fn severity(level: LogLevel) -> u8 {
    match level {
        LogLevel::Trace => 0,
        LogLevel::Debug => 1,
        LogLevel::Info => 2,
        LogLevel::Warn => 3,
        LogLevel::Error => 4,
    }
}

fn private_dir(file: &File) -> bool {
    file.metadata().ok().is_some_and(|m| {
        m.is_dir() && m.uid() == rustix::process::geteuid().as_raw() && m.mode() & 0o7777 == 0o700
    })
}

// Ordinary settings can tune the allowlist filter, but cannot opt in.
// Read a bounded physical regular snapshot; no-follow and NOATIME.
fn configured_level(root: &File) -> LogLevel {
    let value = (|| -> Option<serde_json::Value> {
        let fd = super::open_entry(root, SETTINGS).ok()??;
        let (_, bytes) = read_regular(&fd, MAX_SETTINGS_BYTES, |m| {
            m.is_file()
                && m.uid() == rustix::process::geteuid().as_raw()
                && m.nlink() == 1
                && m.mode() & 0o7022 == 0
        })?;
        serde_json::from_slice(&bytes).ok()
    })();
    value
        .as_ref()
        .and_then(|v| v.get("logLevel"))
        .and_then(|v| v.as_str())
        .and_then(LogLevel::from_wire)
        .unwrap_or(LogLevel::Info)
}

fn slot(dir: &File, name: &str) -> Result<bool, ()> {
    match openat(
        dir,
        name,
        OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Err(Errno::NOENT) => Ok(false),
        Ok(fd) => {
            let file = File::from(fd);
            if !private_regular(&file) || file.metadata().map_err(|_| ())?.len() > MAX_BYTES as u64
            {
                return Err(());
            }
            Ok(true)
        }
        Err(_) => Err(()),
    }
}

fn owned_location(root: &File, root_path: &Path, dir: &File, dir_path: &Path) -> bool {
    owned_profile_dir(root)
        && private_dir(dir)
        && verified_path(root, root_path)
        && verified_path(dir, dir_path)
}

#[cfg(test)]
fn write_at(
    root: &File,
    root_path: &Path,
    consent: &SavedConsent,
    bytes: &[u8],
) -> Result<Publication, ()> {
    write_at_checked(root, root_path, consent, bytes, || true)
}

fn write_at_checked(
    root: &File,
    root_path: &Path,
    consent: &SavedConsent,
    bytes: &[u8],
    still_accepted: impl Fn() -> bool,
) -> Result<Publication, ()> {
    if bytes.is_empty()
        || bytes.len() > MAX_BYTES
        || !owned_profile_dir(root)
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
    let mut staged = File::from(
        openat(
            &dir,
            ".",
            OFlags::WRONLY | OFlags::TMPFILE | OFlags::CLOEXEC,
            MODE_FILE,
        )
        .map_err(|_| ())?,
    );
    fchmod(&staged, MODE_FILE).map_err(|_| ())?;
    staged
        .write_all(bytes)
        .and_then(|_| staged.sync_all())
        .map_err(|_| ())?;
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
        match linkat(
            CWD,
            fd_path(&staged),
            &dir,
            name.as_str(),
            AtFlags::SYMLINK_FOLLOW,
        ) {
            Ok(()) => {
                return Ok(if dir.sync_all().is_ok() && root.sync_all().is_ok() {
                    Publication::Published
                } else {
                    Publication::PublishedDurabilityUnknown
                });
            }
            Err(Errno::EXIST) if slot(&dir, &name)? => continue,
            _ => return Err(()),
        }
    }
    Ok(Publication::StorageFull)
}

impl ProfileAnchor {
    /// Call only after the ordinary GUI has successfully opened its repository.
    /// At most three fixed events per launch; no writable handle is returned.
    pub fn publish_after_open(self, events: [Option<StartupEvent>; 3]) -> Publication {
        self.publish_with_level(None, events)
    }

    fn publish_with_level(
        self,
        fixture_level: Option<LogLevel>,
        events: [Option<StartupEvent>; 3],
    ) -> Publication {
        let _lock = match self.lock(false) {
            Ok(lock) => lock,
            Err(LockFailure::Busy) => return Publication::ConsentBusy,
            Err(LockFailure::Unavailable) => return Publication::UnverifiedProfile,
        };
        let Ok(ConsentEntry::Present(consent)) = ConsentEntry::read(&self.root) else {
            return Publication::NotEnabled;
        };
        if !consent.enabled {
            return Publication::NotEnabled;
        }
        let bytes = event_bytes(
            fixture_level.unwrap_or_else(|| configured_level(&self.root)),
            events,
        );
        if bytes.is_empty() {
            return Publication::Filtered;
        }
        write_at_checked(&self.root, &self.path, &consent, &bytes, || {
            self.is_current()
        })
        .unwrap_or(Publication::Unavailable)
    }
}

#[cfg(test)]
pub(crate) fn publish(
    profile: super::DefaultProfile<'_>,
    level: LogLevel,
    events: [Option<StartupEvent>; 3],
) -> Publication {
    let Some(anchor) = ProfileAnchor::capture(profile) else {
        return Publication::Unavailable;
    };
    anchor.publish_with_level(Some(level), events)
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
    use crate::startup_diagnostics_consent::{DefaultProfile, CONSENT_FILE};
    use std::{
        fs,
        os::unix::fs::{symlink, MetadataExt, PermissionsExt},
        path::PathBuf,
    };
    const YES: &[u8] = br#"{"version":1,"enabled":true}"#;

    struct Lab {
        _work: tempfile::TempDir,
        base: PathBuf,
        root: PathBuf,
        store: PathBuf,
        consent: PathBuf,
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
            let consent = root.join(CONSENT_FILE);
            fs::write(&consent, YES).unwrap();
            fs::set_permissions(&consent, fs::Permissions::from_mode(0o600)).unwrap();
            Self {
                _work: work,
                base,
                root,
                store,
                consent,
            }
        }
        fn profile(&self) -> DefaultProfile<'_> {
            DefaultProfile {
                connections: &self.store,
                override_present: false,
                xdg_data_home: Some(self.base.as_os_str()),
                home: None,
            }
        }
        fn publish(&self) -> Publication {
            publish(
                self.profile(),
                LogLevel::Info,
                [Some(StartupEvent::GuiStarting), None, None],
            )
        }
        fn diagnostics(&self) -> PathBuf {
            self.root.join(LEAF)
        }
    }

    #[test]
    fn never_activates_without_opt_in_or_creates_a_profile() {
        let lab = Lab::new();
        fs::remove_file(&lab.consent).unwrap();
        assert_eq!(lab.publish(), Publication::NotEnabled);
        assert!(!lab.diagnostics().exists());
        fs::write(&lab.consent, YES).unwrap();
        fs::set_permissions(&lab.consent, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(
            publish(
                lab.profile(),
                LogLevel::Warn,
                [Some(StartupEvent::GuiStarting), None, None]
            ),
            Publication::Filtered
        );
        let mut profile = lab.profile();
        profile.override_present = true;
        assert_eq!(
            publish(
                profile,
                LogLevel::Trace,
                [Some(StartupEvent::GuiStarting), None, None]
            ),
            Publication::Unavailable
        );
        assert!(!lab.diagnostics().exists());
        fs::remove_file(&lab.consent).unwrap();
        fs::remove_file(&lab.store).unwrap();
        fs::remove_dir(&lab.root).unwrap();
        assert_eq!(lab.publish(), Publication::Unavailable);
        assert!(!lab.root.exists());
    }

    #[test]
    fn published_events_are_exact_private_and_bounded_without_overwrite() {
        let lab = Lab::new();
        assert_eq!(
            publish(
                lab.profile(),
                LogLevel::Debug,
                [
                    Some(StartupEvent::OpeningProfile),
                    Some(StartupEvent::TrayInitialized),
                    Some(StartupEvent::GuiStarting)
                ]
            ),
            Publication::Published
        );
        let first = lab.diagnostics().join("startup-00.jsonl");
        let exact =
            b"{\"v\":1,\"event\":\"opening_profile\"}\n{\"v\":1,\"event\":\"gui_starting\"}\n";
        assert_eq!(fs::read(&first).unwrap(), exact);
        assert_eq!(fs::metadata(&first).unwrap().mode() & 0o7777, 0o600);
        assert_eq!(
            fs::metadata(lab.diagnostics()).unwrap().mode() & 0o7777,
            0o700
        );
        for _ in 1..SLOTS {
            assert_eq!(lab.publish(), Publication::Published);
        }
        assert_eq!(lab.publish(), Publication::StorageFull);
        assert_eq!(fs::read_dir(lab.diagnostics()).unwrap().count(), SLOTS);
        assert_eq!(fs::read(&first).unwrap(), exact);
        assert_eq!(fs::read(&lab.store).unwrap(), b"synthetic sentinel bytes");
    }

    #[test]
    fn refuses_a_displaced_profile_descriptor_and_never_touches_its_replacement() {
        let lab = Lab::new();
        let profile = ProfileAnchor::capture(lab.profile()).unwrap();
        let path = &profile.path;
        let anchored = &profile.root;
        let Ok(ConsentEntry::Present(proof)) = ConsentEntry::read(anchored) else {
            panic!("expected consent");
        };
        let moved = lab.base.join("moved-owner");
        fs::rename(&lab.root, &moved).unwrap();
        fs::create_dir(&lab.root).unwrap();
        fs::set_permissions(&lab.root, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(write_at(anchored, path, &proof, b"synthetic"), Err(()));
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
        File::open(&lab.consent)
            .unwrap()
            .set_times(
                std::fs::FileTimes::new()
                    .set_accessed(std::time::UNIX_EPOCH + std::time::Duration::from_secs(10)),
            )
            .unwrap();
        let original_settings = fs::metadata(&lab.consent).unwrap();
        assert_eq!(lab.publish(), Publication::Published);
        let after = fs::metadata(&lab.root).unwrap();
        assert_eq!(
            (after.dev(), after.ino(), after.uid(), after.mode()),
            (
                original.dev(),
                original.ino(),
                original.uid(),
                original.mode()
            )
        );
        let after_settings = fs::metadata(&lab.consent).unwrap();
        assert_eq!(
            (
                after_settings.atime(),
                after_settings.atime_nsec(),
                after_settings.mode()
            ),
            (
                original_settings.atime(),
                original_settings.atime_nsec(),
                original_settings.mode()
            )
        );
        assert_eq!(
            fs::metadata(lab.diagnostics()).unwrap().mode() & 0o7777,
            0o700
        );
        assert_eq!(
            fs::metadata(lab.diagnostics().join("startup-00.jsonl"))
                .unwrap()
                .mode()
                & 0o7777,
            0o600
        );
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
            let threads: Vec<_> = (0..workers)
                .map(|_| {
                    scope.spawn(|| {
                        ready.wait();
                        lab.publish()
                    })
                })
                .collect();
            threads
                .into_iter()
                .map(|t| t.join().unwrap())
                .collect::<Vec<_>>()
        });
        assert_eq!(
            outcomes
                .iter()
                .filter(|&&p| p == Publication::Published)
                .count(),
            SLOTS - 1
        );
        assert_eq!(
            outcomes
                .iter()
                .filter(|&&p| p == Publication::StorageFull)
                .count(),
            workers - (SLOTS - 1)
        );
        let all = fs::read_dir(lab.diagnostics())
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(all.len(), SLOTS);
        assert_eq!(fs::metadata(&first).unwrap().ino(), identity);
        for index in 0..SLOTS {
            let path = lab.diagnostics().join(format!("startup-{index:02}.jsonl"));
            assert_eq!(
                fs::read(&path).unwrap(),
                b"{\"v\":1,\"event\":\"gui_starting\"}\n"
            );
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
        let profile = DefaultProfile {
            connections: &alias_store,
            override_present: false,
            xdg_data_home: Some(alias.as_os_str()),
            home: None,
        };
        assert_eq!(
            publish(
                profile,
                LogLevel::Info,
                [Some(StartupEvent::GuiStarting), None, None]
            ),
            Publication::Unavailable
        );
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
