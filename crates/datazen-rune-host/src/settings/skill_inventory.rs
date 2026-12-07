//! Explicitly requested inventory of an already approved directory. No HOME
//! discovery or custom-path resolution; no tool dispatch, bodies or writes.
use rustix::fs::{openat, Dir, FileType, Mode, OFlags};
use std::{collections::HashSet, fs::File, os::fd::BorrowedFd, os::unix::fs::MetadataExt};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum InventoryError { Unavailable, Limit }

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SkillRow {
    pub name: String,
    pub selected: bool,
}

pub(crate) fn read(
    directory: BorrowedFd<'_>,
    selected: &HashSet<String>,
) -> Result<Vec<SkillRow>, InventoryError> {
    use InventoryError::*;
    let mut rows = Vec::new();
    let safe = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
    for (index, entry) in Dir::read_from(directory).map_err(|_| Unavailable)?.enumerate() {
        if index >= 258 { return Err(Limit); }
        let entry = entry.map_err(|_| Unavailable)?;
        let id = entry.file_name();
        if id.to_bytes().len() > 255 || matches!(id.to_bytes(), b"." | b"..") { continue; }
        if entry.file_type() == FileType::Symlink { continue; }
        let Ok(key) = id.to_str() else { continue; };
        let child = match openat(directory, id, safe | OFlags::DIRECTORY, Mode::empty()) {
            Ok(value) => value,
            Err(rustix::io::Errno::NOTDIR | rustix::io::Errno::LOOP) => continue,
            Err(_) => return Err(Unavailable),
        };
        let fd = match openat(&child, "SKILL.md", safe, Mode::empty()) {
            Ok(value) => value,
            Err(rustix::io::Errno::NOENT | rustix::io::Errno::LOOP) => continue,
            Err(_) => return Err(Unavailable),
        };
        let f = File::from(fd);
        let meta = f.metadata().map_err(|_| Unavailable)?;
        if !meta.is_file() || meta.nlink() != 1 { continue; }
        if let Some(name) = datazen::ai::skills::inventory_name(f, key) {
            rows.push((key.to_owned(), SkillRow { name, selected: selected.contains(&format!("custom:{key}")) }));
        }
    }
    rows.sort_by(|a,b| a.0.cmp(&b.0));
    Ok(rows.into_iter().map(|(_, row)| row).collect())
}

#[cfg(feature = "native-settings-skill-inventory")]
pub(crate) fn begin(path: std::path::PathBuf) -> Option<std::sync::mpsc::Receiver<Result<Vec<String>, ()>>> {
    use std::{os::fd::AsFd, sync::atomic::{AtomicBool, Ordering}};
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::AcqRel) { return None; }
    struct Slot;
    impl Drop for Slot { fn drop(&mut self) { BUSY.store(false, Ordering::Release); } }
    let slot = Slot;
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::Builder::new().name("skill-inventory".into()).spawn(move || {
        let slot = slot;
        let found = crate::native_ai_context_selected_dir::open_exact(&path)
            .ok_or(()).and_then(|root| read(root.as_fd(), &HashSet::new()).map_err(|_| ()))
            .map(|rows| rows.into_iter().map(|row| row.name).collect());
        drop(slot);
        let _ = tx.send(found);
    }).ok()?;
    Some(rx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::{fd::AsFd, unix::fs::symlink}};
    #[test]
    fn approved_directory_only_no_body_or_decoy() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("approved");
        fs::create_dir_all(root.join("one")).unwrap();
        fs::write(root.join("one/SKILL.md"), b"---\nname: example\n---\n\xffsecret").unwrap();
        let other = temp.path().join("outside");
        fs::create_dir(&other).unwrap();
        fs::write(other.join("SKILL.md"), "---\nname: outside\n---\n").unwrap();
        symlink(&other, root.join("decoy")).unwrap();
        let dir = File::open(root).unwrap();
        assert_eq!(read(dir.as_fd(), &HashSet::from(["custom:one".into()])),
                   Ok(vec![SkillRow{name:"example".into(),selected:true}]));
    }

    #[cfg(feature = "native-settings-skill-inventory")]
    #[test]
    fn worker_returns_names_empty_or_denial_without_persisting_anything() {
        use std::{os::unix::fs::DirBuilderExt, time::Duration};
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path().canonicalize().unwrap().join("approved");
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
        let lookup = |path| begin(path).unwrap().recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(lookup(root.clone()), Ok(vec![]));
        fs::create_dir(root.join("sample")).unwrap();
        let manifest = root.join("sample/SKILL.md");
        let original = b"---\nname: example\n---\nsynthetic body";
        fs::write(&manifest, original).unwrap();
        assert_eq!(lookup(root.clone()), Ok(vec!["example".to_string()]));
        assert_eq!(lookup(root.join("missing")), Err(()));
        assert_eq!(fs::read(manifest).unwrap(), original);
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        assert_eq!(fs::read_dir(fixture.path()).unwrap().count(), 1);
    }

    #[test]
    fn scan_fails_closed_on_excess_candidates() {
        let fixture = tempfile::tempdir().unwrap();
        for i in 0..259 {
            fs::create_dir(fixture.path().join(format!("not-a-skill-{i}"))).unwrap();
        }
        let dir = File::open(fixture.path()).unwrap();
        assert_eq!(read(dir.as_fd(), &HashSet::new()), Err(InventoryError::Limit));
    }
}
