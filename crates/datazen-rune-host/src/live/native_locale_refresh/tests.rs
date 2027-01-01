use super::*;
use crate::startup_diagnostics_consent::DefaultProfile;
use datazen_ui_api::{
    ports::{LocalizationPort, PreferencesPort}, DesktopAdapter, Setting,
};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    os::unix::fs::{symlink, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

pub(super) struct Fixture {
    pub(super) xdg: tempfile::TempDir,
    pub(super) profile: PathBuf,
}

fn owned_file(path: &Path, bytes: &[u8]) {
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(path)
        .unwrap();
    file.write_all(bytes).unwrap();
}

impl Fixture {
    pub(super) fn new() -> Self {
        let xdg = tempfile::tempdir().unwrap();
        let profile = xdg.path().join("datazen-native");
        fs::create_dir(&profile).unwrap();
        fs::set_permissions(&profile, fs::Permissions::from_mode(0o700)).unwrap();
        owned_file(&profile.join("connections.json"), br#"{"connections":[]}"#);
        owned_file(
            &profile.join(SETTINGS),
            br#"{"ui":{"language":"en","keep":7},"sentinel":"ignore"}"#,
        );
        let pack = profile.join("language-packs/ja");
        fs::create_dir_all(&pack).unwrap();
        fs::set_permissions(&pack, fs::Permissions::from_mode(0o700)).unwrap();
        fs::set_permissions(pack.parent().unwrap(), fs::Permissions::from_mode(0o700)).unwrap();
        owned_file(
            &pack.join("manifest.json"),
            br#"{"packVersion":1,"code":"ja","label":"Japanese","version":"1.0.0"}"#,
        );
        owned_file(&pack.join("core.json"), br#"{"common.ok":"first"}"#);
        Self { xdg, profile }
    }

    pub(super) fn anchor(&self) -> ProfileAnchor {
        ProfileAnchor::capture(DefaultProfile {
            connections: &self.profile.join("connections.json"),
            override_present: false,
            xdg_data_home: Some(self.xdg.path().as_os_str()),
            home: None,
        })
        .expect("known synthetic default profile")
    }

    pub(super) fn adapter(&self) -> LiveAdapter {
        LiveAdapter::with_file_repository(
            Arc::new(
                crate::FileConnectionRepository::open(&self.profile.join("connections.json"))
                    .unwrap(),
            ),
            &self.profile,
        )
    }

    pub(super) fn replace(&self, path: &Path, replacement: &[u8]) {
        let pending = self.xdg.path().join("benign-replacement");
        owned_file(&pending, replacement);
        fs::rename(pending, path).unwrap();
    }
}

// Compare ordinary identity and contents, never stringify the receipt.
pub(super) fn identity(path: &Path) -> ((u64, u64), u32, (i64, i64), (i64, i64), Vec<u8>) {
    let m = fs::metadata(path).unwrap();
    (
        (m.dev(), m.ino()),
        m.mode(),
        (m.mtime(), m.mtime_nsec()),
        (m.ctime(), m.ctime_nsec()),
        fs::read(path).unwrap(),
    )
}

#[test]
fn native_locale_observer_two_live_adapters_refresh_only_the_explicit_cache() {
    let f = Fixture::new();
    let a = f.adapter();
    let mut b = f.adapter();
    let mut observer = NativeLocaleObserver::new(f.anchor());
    let config = f.profile.join(SETTINGS);
    let connections = f.profile.join("connections.json");
    let package = f.profile.join("language-packs/ja/core.json");
    let initial_a = a.settings_document.lock().unwrap().clone();
    let original_connections = identity(&connections);
    assert!(observer.refresh(&a));
    assert_eq!(observer.snapshot().0, BuiltinLanguage::English);
    assert!(observer.snapshot().1.is_none());

    b.select_native_custom_language(Some("ja")).unwrap();
    assert!(a.native_active_custom_language().is_none());
    assert!(
        observer.snapshot().1.is_none(),
        "cache accessor does not query disk"
    );
    let initial_observation = [identity(&config), identity(&package)];
    assert!(observer.refresh(&a));
    let original = Arc::clone(observer.snapshot().1.unwrap());
    assert_eq!(original.messages["common.ok"], "first");
    assert!(!observer.refresh(&a));
    assert!(Arc::ptr_eq(observer.snapshot().1.unwrap(), &original));
    assert_eq!([identity(&config), identity(&package)], initial_observation);

    f.replace(&package, br#"{"common.ok":"other"}"#);
    assert!(Arc::ptr_eq(observer.snapshot().1.unwrap(), &original));
    let replacement_observation = [identity(&config), identity(&package)];
    assert!(observer.refresh(&a));
    let replacement = Arc::clone(observer.snapshot().1.unwrap());
    assert_eq!(
        (&replacement.code, &replacement.label),
        (&original.code, &original.label)
    );
    assert_eq!(replacement.messages["common.ok"], "other");
    assert_eq!(original.messages["common.ok"], "first");
    assert!(!Arc::ptr_eq(&replacement, &original));
    assert_eq!(
        [identity(&config), identity(&package)],
        replacement_observation
    );

    b.write_ui_setting(Setting::BuiltinLanguage {
        locale: BuiltinLanguage::SimplifiedChinese,
    })
    .unwrap();
    assert!(observer.refresh(&a));
    assert_eq!(observer.snapshot().0, BuiltinLanguage::SimplifiedChinese);
    assert!(observer.snapshot().1.is_none());
    assert!(!observer.refresh(&a));
    assert!(a.native_active_custom_language().is_none());
    assert_eq!(*a.settings_document.lock().unwrap(), initial_a);
    assert_eq!(identity(&connections), original_connections);
}

#[test]
fn native_locale_observer_drops_invalid_or_unproven_custom_without_rewriting() {
    let f = Fixture::new();
    let a = f.adapter();
    let mut b = f.adapter();
    let mut observer = NativeLocaleObserver::new(f.anchor());
    let config = f.profile.join(SETTINGS);
    let pack = f.profile.join("language-packs/ja");
    b.select_native_custom_language(Some("ja")).unwrap();
    assert!(observer.refresh(&a));
    let old = observer.snapshot().1.unwrap().clone();
    let expected_prefs = identity(&config);
    let held = f.xdg.path().join("held-pack");
    fs::rename(&pack, &held).unwrap();
    assert!(observer.refresh(&a));
    assert!(observer.snapshot().1.is_none());
    assert_eq!(observer.snapshot().0, BuiltinLanguage::English);
    assert_eq!(identity(&config), expected_prefs);
    assert!(!pack.exists());
    fs::rename(held, &pack).unwrap();
    assert!(observer.refresh(&a));

    let invalid = br#"{"ui":{"language":"en","language":"zh-CN","nativeCustomLanguage":"ja"}}"#;
    f.replace(&config, invalid);
    let bad = identity(&config);
    assert!(observer.refresh(&a));
    assert!(observer.snapshot().1.is_none());
    assert_eq!(observer.snapshot().0, BuiltinLanguage::English);
    assert_eq!(identity(&config), bad);

    let fresh = br#"{"ui":{"language":"en","nativeCustomLanguage":"ja"}}"#;
    f.replace(&config, fresh);
    assert!(observer.refresh(&a));
    fs::remove_file(&config).unwrap();
    assert!(observer.refresh(&a));
    assert!(observer.snapshot().1.is_none());
    assert!(!config.exists());
    owned_file(&config, fresh);
    assert!(observer.refresh(&a));

    let other = f.xdg.path().join("not-the-profile-settings");
    owned_file(&other, fresh);
    fs::remove_file(&config).unwrap();
    symlink(&other, &config).unwrap();
    let other_identity = identity(&other);
    assert!(observer.refresh(&a));
    assert!(observer.snapshot().1.is_none());
    assert!(fs::symlink_metadata(&config).unwrap().is_symlink());
    assert_eq!(identity(&other), other_identity);
    assert_eq!(old.messages["common.ok"], "first");

    f.replace(&config, fresh);
    assert!(observer.refresh(&a));
    let alien = Fixture::new();
    assert!(observer.refresh(&alien.adapter()));
    assert!(
        observer.snapshot().1.is_none(),
        "matching launch-approved root is required"
    );
    assert_eq!(observer.snapshot().0, BuiltinLanguage::English);
}

#[test]
fn native_locale_observer_rejects_an_observed_settings_revision_after_benign_rename() {
    let f = Fixture::new();
    let anchor = f.anchor();
    let root = anchor.try_clone_current_root().unwrap();
    let uid = root.metadata().unwrap().uid();
    let observed = read_settings(&root, uid).unwrap();
    let changed = br#"{"ui":{"language":"zh-CN","keep":7},"sentinel":"ignore"}"#;
    f.replace(&f.profile.join(SETTINGS), changed);
    assert!(!observed.still_named(&root, uid));
    let latest = read_settings(&root, uid).unwrap();
    assert_eq!(latest.bytes, changed);
    assert_eq!(
        preferences(&latest.bytes),
        Some((BuiltinLanguage::SimplifiedChinese, None))
    );
}
