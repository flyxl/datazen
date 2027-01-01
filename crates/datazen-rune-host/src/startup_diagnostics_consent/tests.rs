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
