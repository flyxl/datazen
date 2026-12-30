//! Explicit, launch-authorized Linux locale observation. Not wired to the
//! production adapter's locale cache, startup, UI, polling, or settings writes.

use super::LiveAdapter;
use crate::startup_diagnostics_consent::ProfileAnchor;
use datazen::language_packs::descriptor_reader::{
    read_installed_pack, InstalledPackRead, InstalledPackRevision,
};
use datazen_ui_api::{BuiltinLanguage, LanguagePackMessages};
use rustix::{
    fs::{open, openat, Mode, OFlags},
    io::Errno,
};
use serde::{Deserialize, Deserializer};
use serde_json::value::RawValue;
use std::{
    fs::File,
    io::Read,
    os::{fd::AsRawFd, unix::fs::MetadataExt},
    sync::Arc,
};

pub(super) mod worker;

const SETTINGS: &str = "settings.json";
const CAP: u64 = 4 * 1024 * 1024;
const NOFOLLOW: OFlags = OFlags::PATH.union(OFlags::NOFOLLOW).union(OFlags::CLOEXEC);
const READ: OFlags = OFlags::RDONLY
    .union(OFlags::NONBLOCK)
    .union(OFlags::NOATIME)
    .union(OFlags::CLOEXEC);

/// A future caller can retain this private observer on the same render owner
/// as the launch-approved anchor. It never trusts a new root on refresh.
pub(super) struct NativeLocaleObserver {
    authority: ProfileAnchor,
    builtin: BuiltinLanguage,
    custom: Option<ObservedPack>,
}

type Observation = Option<(BuiltinLanguage, Option<InstalledPackRead>)>;

/// Nested result keeps an invalid launch anchor distinct from invalid locale
/// data, which may become readable again without changing authority.
struct AuthorityLost;

struct ObservedPack {
    revision: InstalledPackRevision,
    messages: Arc<LanguagePackMessages>,
}

impl NativeLocaleObserver {
    pub(super) fn new(authority: ProfileAnchor) -> Self {
        Self {
            authority,
            builtin: BuiltinLanguage::default(),
            custom: None,
        }
    }

    /// Cache-only access, with no per-paint I/O. Existing stock accessors and
    /// other cached host preferences are intentionally unchanged.
    pub(super) fn snapshot(&self) -> (BuiltinLanguage, Option<&Arc<LanguagePackMessages>>) {
        (self.builtin, self.custom.as_ref().map(|p| &p.messages))
    }

    /// Explicit observation only. On malformed/missing/unstable authority
    /// retire any custom pack and retain the last verified builtin fallback.
    pub(super) fn refresh(&mut self, adapter: &LiveAdapter) -> bool {
        let observed = if self.matches_adapter(adapter) {
            self.observe_bound().ok().flatten()
        } else {
            None
        };
        self.adopt(observed)
    }

    fn adopt(&mut self, observed: Observation) -> bool {
        let (builtin, pack) = observed.unwrap_or((self.builtin, None));
        let builtin_changed = self.builtin != builtin;
        self.builtin = builtin;
        match pack {
            None => {
                let had_custom = self.custom.take().is_some();
                builtin_changed || had_custom
            }
            Some(pack) => {
                if self
                    .custom
                    .as_ref()
                    .is_some_and(|old| old.revision == pack.revision)
                {
                    return builtin_changed;
                }
                self.custom = Some(ObservedPack {
                    revision: pack.revision,
                    messages: Arc::new(LanguagePackMessages {
                        code: pack.messages.code,
                        label: pack.messages.label,
                        messages: pack.messages.messages,
                    }),
                });
                true
            }
        }
    }

    fn matches_adapter(&self, adapter: &LiveAdapter) -> bool {
        self.authority.app_root_matches(&adapter.data_dir)
            && adapter
                .rename_repository
                .as_ref()
                .is_some_and(|repository| {
                    repository.uses_connection_store(&adapter.data_dir.join("connections.json"))
                })
    }

    fn observe_bound(&self) -> Result<Observation, AuthorityLost> {
        let root = self
            .authority
            .try_clone_current_root()
            .ok_or(AuthorityLost)?;
        let observed = (|| {
            let uid = root.metadata().ok()?.uid();
            let prefs = read_settings(&root, uid)?;
            let (builtin, custom) = preferences(&prefs.bytes)?;
            // A missing/invalid pack cannot affect the validated builtin choice.
            let pack = custom.and_then(|code| read_installed_pack(&root, code.as_str()).ok());
            // Bracket the pack observation with the same rooted settings
            // receipt. This does not serialize external writers.
            prefs.still_named(&root, uid).then_some((builtin, pack))
        })();
        if !self.authority.is_current() {
            return Err(AuthorityLost);
        }
        Ok(observed)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    node: (u64, u64),
    mode: u32,
    length: u64,
    changed: (i64, i64),
    modified: (i64, i64),
}

fn regular(file: &File, uid: u32) -> Option<Stamp> {
    let m = file.metadata().ok()?;
    if !m.is_file()
        || m.uid() != uid
        || m.nlink() != 1
        || m.mode() & 0o7022 != 0
        || !(1..=CAP).contains(&m.len())
    {
        return None;
    }
    Some(Stamp {
        node: (m.dev(), m.ino()),
        mode: m.mode(),
        length: m.len(),
        changed: (m.ctime(), m.ctime_nsec()),
        modified: (m.mtime(), m.mtime_nsec()),
    })
}

fn pin(root: &File) -> Result<File, Errno> {
    openat(root, SETTINGS, NOFOLLOW, Mode::empty()).map(File::from)
}

struct ObservedSettings {
    pinned: File,
    stamp: Stamp,
    bytes: Vec<u8>,
}

impl ObservedSettings {
    fn still_named(&self, root: &File, uid: u32) -> bool {
        regular(&self.pinned, uid) == Some(self.stamp)
            && pin(root).ok().and_then(|entry| regular(&entry, uid)) == Some(self.stamp)
    }
}

fn read_settings(root: &File, uid: u32) -> Option<ObservedSettings> {
    // This metadata-only open cannot read a nonregular entry or follow a
    // symlink. Its validated descriptor, never the profile path, does I/O.
    let pinned = pin(root).ok()?;
    let stamp = regular(&pinned, uid)?;
    let mut readable = File::from(
        open(
            format!("/proc/self/fd/{}", pinned.as_raw_fd()),
            READ,
            Mode::empty(),
        )
        .ok()?,
    );
    if regular(&readable, uid)? != stamp {
        return None;
    }
    let mut bytes = Vec::with_capacity(stamp.length as usize);
    (&mut readable)
        .take(stamp.length + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 != stamp.length || regular(&readable, uid)? != stamp {
        return None;
    }
    let read = ObservedSettings {
        pinned,
        stamp,
        bytes,
    };
    read.still_named(root, uid).then_some(read)
}

fn present<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<&'de RawValue>, D::Error> {
    // Distinguish an absent field from a present null.
    <&RawValue>::deserialize(deserializer).map(Some)
}

fn preferences(bytes: &[u8]) -> Option<(BuiltinLanguage, Option<String>)> {
    #[derive(Deserialize)]
    struct Document<'a> {
        #[serde(default, borrow, deserialize_with = "present")]
        ui: Option<&'a RawValue>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Ui<'a> {
        #[serde(default, borrow, deserialize_with = "present")]
        language: Option<&'a RawValue>,
        #[serde(default, borrow, deserialize_with = "present")]
        native_custom_language: Option<&'a RawValue>,
    }
    // serde's structs also accept sequences. Require objects; derive then
    // rejects duplicates of the owned fields and ignores unrelated fields.
    let text = std::str::from_utf8(bytes).ok()?;
    if !text.trim_start().starts_with('{') {
        return None;
    }
    let root: Document<'_> = serde_json::from_str(text).ok()?;
    let Some(ui) = root.ui else {
        return Some((BuiltinLanguage::default(), None));
    };
    if !ui.get().trim_start().starts_with('{') {
        return None;
    }
    let ui: Ui<'_> = serde_json::from_str(ui.get()).ok()?;
    let builtin = match ui.language {
        Some(raw) => BuiltinLanguage::from_code(&serde_json::from_str::<String>(raw.get()).ok()?)?,
        None => BuiltinLanguage::default(),
    };
    // A corrupt custom field does not invalidate a valid builtin preference.
    let custom = ui
        .native_custom_language
        .and_then(|raw| serde_json::from_str::<String>(raw.get()).ok());
    Some((builtin, custom))
}

#[cfg(test)]
mod tests {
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
}
