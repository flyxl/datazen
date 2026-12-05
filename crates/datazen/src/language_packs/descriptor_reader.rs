//! Linux-only read-only installed language-pack snapshot.
//!
//! The caller supplies an already verified, retained app-profile directory
//! descriptor. Nothing resolves a configured profile path or acquires/creates
//! the catalog writer lease. This is a bounded observation, not a transaction
//! against uncooperative filesystem changes after the observation.

use rustix::fs::{open, openat, Dir, Mode, OFlags};
use rustix::io::Errno;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{File, Metadata},
    io::Read,
    os::{fd::AsRawFd, unix::fs::MetadataExt},
};

use super::{
    manifest::{validate_locale_code, BUILTIN_LOCALE_CODES},
    validate_message_key, validate_message_value, LanguagePackManifest, LanguagePackMessages,
    LANGUAGE_PACK_DOMAINS, MANIFEST_FILE,
};

const CATALOG: &str = "language-packs";
const MANIFEST_CAP: u64 = 64 * 1024;
const TOTAL_CAP: u64 = 32 * 1024 * 1024;
const DIR_FLAGS: OFlags = OFlags::RDONLY.union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW).union(OFlags::NOATIME).union(OFlags::CLOEXEC);
const PIN_FLAGS: OFlags = OFlags::PATH.union(OFlags::NOFOLLOW).union(OFlags::CLOEXEC);
const READ_FLAGS: OFlags = OFlags::RDONLY.union(OFlags::NONBLOCK)
    .union(OFlags::NOATIME).union(OFlags::CLOEXEC);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReadError {
    Missing,
    Invalid,
    Changed,
    Unavailable,
}

#[derive(Debug, PartialEq, Eq)]
pub struct InstalledPackRevision {
    profile: (u64, u64),
    catalog: (u64, u64),
    package: Stamp,
    leaves: Vec<(String, Stamp)>,
}

#[derive(Debug)]
pub struct InstalledPackRead {
    pub messages: LanguagePackMessages,
    pub revision: InstalledPackRevision,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    dev: u64,
    inode: u64,
    owner: u32,
    mode: u32,
    links: u64,
    length: u64,
    changed: (i64, i64),
    modified: (i64, i64),
}

impl Stamp {
    fn read(file: &File) -> Result<Self, ReadError> {
        Ok(Self::new(&file.metadata().map_err(|_| ReadError::Unavailable)?))
    }

    fn new(meta: &Metadata) -> Self {
        Self {
            dev: meta.dev(), inode: meta.ino(), owner: meta.uid(),
            mode: meta.mode(), links: meta.nlink(), length: meta.len(),
            changed: (meta.ctime(), meta.ctime_nsec()),
            modified: (meta.mtime(), meta.mtime_nsec()),
        }
    }

    fn node(self) -> (u64, u64) { (self.dev, self.inode) }
}

fn open_failure(error: Errno) -> ReadError {
    match error {
        Errno::NOENT => ReadError::Missing,
        Errno::NOTDIR | Errno::LOOP => ReadError::Invalid,
        _ => ReadError::Unavailable,
    }
}

fn checked_dir(file: &File, owner: u32) -> Result<Stamp, ReadError> {
    let meta = file.metadata().map_err(|_| ReadError::Unavailable)?;
    if !meta.is_dir() || meta.uid() != owner || meta.mode() & 0o7022 != 0 {
        return Err(ReadError::Invalid);
    }
    Ok(Stamp::new(&meta))
}

fn enter(directory: &File, name: &str, owner: u32) -> Result<(File, Stamp), ReadError> {
    let file = File::from(openat(directory, name, DIR_FLAGS, Mode::empty()).map_err(open_failure)?);
    let stamp = checked_dir(&file, owner)?;
    Ok((file, stamp))
}

fn pin_leaf(dir: &File, name: &str) -> Result<File, ReadError> {
    openat(dir, name, PIN_FLAGS, Mode::empty()).map(File::from).map_err(open_failure)
}

fn checked_leaf(file: &File, owner: u32, limit: u64) -> Result<Stamp, ReadError> {
    let meta = file.metadata().map_err(|_| ReadError::Unavailable)?;
    if !meta.is_file() || meta.uid() != owner || meta.nlink() != 1
        || meta.mode() & 0o7022 != 0 || meta.len() == 0 || meta.len() > limit
    {
        return Err(ReadError::Invalid);
    }
    Ok(Stamp::new(&meta))
}

fn read_leaf(pinned: &File, receipt: Stamp, owner: u32) -> Result<Vec<u8>, ReadError> {
    // Open only the already checked O_PATH descriptor. Never issue an I/O
    // open on a newly resolved entry name, even with O_NOFOLLOW.
    let mut file = File::from(open(format!("/proc/self/fd/{}", pinned.as_raw_fd()), READ_FLAGS,
        Mode::empty()).map_err(|_| ReadError::Unavailable)?);
    if checked_leaf(&file, owner, receipt.length).ok() != Some(receipt) {
        return Err(ReadError::Changed);
    }
    let mut bytes = Vec::with_capacity(receipt.length as usize);
    (&mut file).take(receipt.length + 1).read_to_end(&mut bytes)
        .map_err(|_| ReadError::Unavailable)?;
    if bytes.len() as u64 != receipt.length || Stamp::read(&file)? != receipt {
        return Err(ReadError::Changed);
    }
    Ok(bytes)
}

fn names(dir: &File) -> Result<BTreeSet<String>, ReadError> {
    let mut result = BTreeSet::new();
    for entry in Dir::read_from(dir).map_err(|_| ReadError::Unavailable)? {
        let entry = entry.map_err(|_| ReadError::Unavailable)?;
        let name = entry.file_name().to_str().map_err(|_| ReadError::Invalid)?;
        if name == "." || name == ".." { continue; }
        if result.len() > LANGUAGE_PACK_DOMAINS.len()
            || (name != MANIFEST_FILE && !name.strip_suffix(".json")
                .is_some_and(|domain| LANGUAGE_PACK_DOMAINS.contains(&domain)))
            || !result.insert(name.to_owned())
        {
            return Err(ReadError::Invalid);
        }
    }
    if !result.contains(MANIFEST_FILE) { return Err(ReadError::Invalid); }
    Ok(result)
}

struct Leaf {
    name: String,
    pinned: File,
    stamp: Stamp,
}

/// Bounded, no-follow read of one installed pack below a trusted profile
/// descriptor. This additive reader is not used by installation or removal.
pub fn read_installed_pack(profile: &File, code: &str) -> Result<InstalledPackRead, ReadError> {
    read_then_check(profile, code, || {})
}

fn read_then_check(
    profile: &File, code: &str, before_final_check: impl FnOnce(),
) -> Result<InstalledPackRead, ReadError> {
    validate_locale_code(code).map_err(|_| ReadError::Invalid)?;
    if BUILTIN_LOCALE_CODES.iter().any(|builtin| builtin.eq_ignore_ascii_case(code)) {
        return Err(ReadError::Invalid);
    }
    let uid = Stamp::read(profile)?.owner;
    let profile_node = checked_dir(profile, uid)?.node();
    let (catalog, cat_stamp) = enter(profile, CATALOG, uid)?;
    let (pack, pack_stamp) = enter(&catalog, code, uid)?;
    let listed = names(&pack)?;

    let mut leaves = Vec::with_capacity(listed.len());
    let mut budget = TOTAL_CAP;
    for name in listed {
        let pinned = pin_leaf(&pack, &name).map_err(|error| {
            if error == ReadError::Missing { ReadError::Changed } else { error }
        })?;
        let limit = if name == MANIFEST_FILE { budget.min(MANIFEST_CAP) } else { budget };
        let stamp = checked_leaf(&pinned, uid, limit)?;
        budget -= stamp.length;
        leaves.push(Leaf { name, pinned, stamp });
    }
    let manifest = leaves.iter().find(|leaf| leaf.name == MANIFEST_FILE).ok_or(ReadError::Invalid)?;
    let manifest: LanguagePackManifest = serde_json::from_slice(&read_leaf(
        &manifest.pinned, manifest.stamp, uid,
    )?).map_err(|_| ReadError::Invalid)?;
    manifest.validate().map_err(|_| ReadError::Invalid)?;
    if manifest.code != code { return Err(ReadError::Invalid); }

    // Match the shared parser: sort domains by filename and let later keys
    // replace earlier keys. Nothing publishes until every domain is valid.
    let mut messages = BTreeMap::new();
    for leaf in leaves.iter().filter(|leaf| leaf.name != MANIFEST_FILE) {
        let map: BTreeMap<String, String> = serde_json::from_slice(&read_leaf(
            &leaf.pinned, leaf.stamp, uid,
        )?).map_err(|_| ReadError::Invalid)?;
        for (key, value) in &map {
            validate_message_key(key).and_then(|()| validate_message_value(key, value))
                .map_err(|_| ReadError::Invalid)?;
        }
        messages.extend(map);
    }

    before_final_check();
    // Compare the actual named entries back to the still-held FDs. Repeat
    // the directory stamps around leaf checks to reject rename/add/remove.
    let same_directories = || -> bool {
        checked_dir(profile, uid).ok().is_some_and(|p| p.node() == profile_node)
            && enter(profile, CATALOG, uid).ok().is_some_and(|(_, s)| s == cat_stamp)
            && enter(&catalog, code, uid).ok().is_some_and(|(_, s)| s == pack_stamp)
            && checked_dir(&pack, uid).ok() == Some(pack_stamp)
    };
    if !same_directories()
        || leaves.iter().any(|leaf| {
            checked_leaf(&leaf.pinned, uid, leaf.stamp.length).ok() != Some(leaf.stamp)
                || pin_leaf(&pack, &leaf.name).ok().and_then(|file|
                    checked_leaf(&file, uid, leaf.stamp.length).ok()) != Some(leaf.stamp)
        })
        || !same_directories()
    {
        return Err(ReadError::Changed);
    }

    Ok(InstalledPackRead {
        messages: LanguagePackMessages { code: manifest.code, label: manifest.label, messages },
        revision: InstalledPackRevision {
            profile: profile_node, catalog: cat_stamp.node(), package: pack_stamp,
            leaves: leaves.into_iter().map(|leaf| (leaf.name, leaf.stamp)).collect(),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::{symlink, PermissionsExt}, path::PathBuf};

    const MANIFEST: &[u8] = br#"{"packVersion":1,"code":"ja","label":"Japanese","version":"1.0.0"}"#;
    const OLD: &[u8] = br#"{"common.ok":"first","common.cancel":"keep"}"#;
    const NEW: &[u8] = br#"{"common.ok":"other","common.cancel":"keep"}"#;

    fn fixture() -> (tempfile::TempDir, File, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let owner = File::open(root.path()).unwrap();
        let pack = root.path().join(CATALOG).join("ja");
        fs::create_dir_all(&pack).unwrap();
        fs::set_permissions(pack.parent().unwrap(), fs::Permissions::from_mode(0o700)).unwrap();
        fs::set_permissions(&pack, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(pack.join(MANIFEST_FILE), MANIFEST).unwrap();
        fs::write(pack.join("core.json"), OLD).unwrap();
        (root, owner, pack)
    }

    #[test]
    fn readonly_locale_snapshot_matches_shared_parse_without_creating_any_files() {
        let (root, owner, pack) = fixture();
        fs::write(pack.join("settings.json"), br#"{"common.ok":"override"}"#).unwrap();
        let before = names(&File::open(&pack).unwrap()).unwrap();
        let one = read_installed_pack(&owner, "ja").unwrap();
        let two = read_installed_pack(&owner, "ja").unwrap();
        let shared = super::super::LanguagePackManager::new(root.path().join(CATALOG))
            .read_messages("ja").unwrap();
        assert_eq!(one.messages.messages, shared.messages);
        assert_eq!(one.messages.code, "ja");
        assert_eq!(one.messages.label, "Japanese");
        assert_eq!(one.messages.messages["common.ok"], "override");
        assert_eq!(one.messages.messages["common.cancel"], "keep");
        assert_eq!(one.revision, two.revision);
        assert_eq!(names(&File::open(&pack).unwrap()).unwrap(), before);
        assert_eq!(fs::read_dir(root.path().join(CATALOG)).unwrap().count(), 1);
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }

    #[test]
    fn readonly_locale_snapshot_rejects_absence_nonregular_and_symlink_without_creating_paths() {
        let empty = tempfile::tempdir().unwrap();
        let owner = File::open(empty.path()).unwrap();
        assert_eq!(read_installed_pack(&owner, "ja").unwrap_err(), ReadError::Missing);
        assert_eq!(fs::read_dir(empty.path()).unwrap().count(), 0);

        let (root, owner, pack) = fixture();
        assert_eq!(read_installed_pack(&owner, "ko").unwrap_err(), ReadError::Missing);
        fs::remove_file(pack.join("core.json")).unwrap();
        fs::create_dir(pack.join("core.json")).unwrap();
        assert_eq!(read_installed_pack(&owner, "ja").unwrap_err(), ReadError::Invalid);
        fs::remove_dir(pack.join("core.json")).unwrap();
        let synthetic_marker = root.path().join("marker.json");
        fs::write(&synthetic_marker, OLD).unwrap();
        symlink(&synthetic_marker, pack.join("core.json")).unwrap();
        assert_eq!(read_installed_pack(&owner, "ja").unwrap_err(), ReadError::Invalid);
        assert_eq!(fs::read(synthetic_marker).unwrap(), OLD);
        fs::remove_file(pack.join("core.json")).unwrap();
        fs::remove_file(pack.join(MANIFEST_FILE)).unwrap();
        assert_eq!(read_installed_pack(&owner, "ja").unwrap_err(), ReadError::Invalid);
    }

    #[test]
    fn readonly_locale_snapshot_rejects_invalid_or_oversized_pinned_bytes() {
        let (_root, owner, pack) = fixture();
        fs::write(pack.join("core.json"), br#"{"__proto__":"unsafe"}"#).unwrap();
        assert_eq!(read_installed_pack(&owner, "ja").unwrap_err(), ReadError::Invalid);
        let sparse = File::create(pack.join("core.json")).unwrap();
        sparse.set_len(TOTAL_CAP + 1).unwrap();
        assert_eq!(read_installed_pack(&owner, "ja").unwrap_err(), ReadError::Invalid);
        assert_eq!(read_installed_pack(&owner, "en").unwrap_err(), ReadError::Invalid);
    }

    #[test]
    fn readonly_locale_snapshot_refuses_a_benign_same_label_replacement_mid_read() {
        let (root, owner, pack) = fixture();
        assert_eq!(OLD.len(), NEW.len());
        let before = read_installed_pack(&owner, "ja").unwrap();
        let replacement = root.path().join("next.json");
        fs::write(&replacement, NEW).unwrap();
        let err = read_then_check(&owner, "ja", || {
            fs::rename(&replacement, pack.join("core.json")).unwrap();
        }).unwrap_err();
        assert_eq!(err, ReadError::Changed);

        let after = read_installed_pack(&owner, "ja").unwrap();
        assert_ne!(before.revision, after.revision);
        assert_eq!(before.messages.code, after.messages.code);
        assert_eq!(before.messages.label, after.messages.label);
        assert_eq!(before.messages.messages["common.ok"], "first");
        assert_eq!(after.messages.messages["common.ok"], "other");
        assert_eq!(fs::read_dir(root.path().join(CATALOG)).unwrap().count(), 1);
    }
}
