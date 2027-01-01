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
mod tests;
