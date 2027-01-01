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
