//! Read-only snapshot for a future workflow picker. A matching receipt
//! observes the past; it is not permission to edit/delete a definition.
use super::{WorkflowDefinitionRecord, WorkflowVisibility};
use std::collections::HashSet;
use crate::startup_diagnostics_consent::ProfileAnchor;
use rustix::fs::{openat, Mode, OFlags};
use std::{fs::{File, Metadata}, io::Read, os::unix::fs::MetadataExt, path::Path};

const LEAF: &str = "workflows.json";
const LIMIT: u64 = 4 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Error { Unavailable, Missing, Changed, Oversize, Invalid, DuplicateId }

#[derive(Debug, PartialEq, Eq)]
struct Stamp(u64, u64, u64, i64, i64, i64, i64);

fn stamp(m: &Metadata) -> Stamp {
    Stamp(m.dev(), m.ino(), m.len(), m.ctime(), m.ctime_nsec(), m.mtime(), m.mtime_nsec())
}

#[derive(PartialEq, Eq)]
pub(super) struct Revision { root: (u64,u64), leaf: Stamp, bytes: Vec<u8> }
pub(super) struct UnknownOriginRow {
    pub(super) id: String,
    pub(super) title: String,
}
pub(super) struct Observation {
    pub(super) rows: Vec<UnknownOriginRow>,
    pub(super) revision: Revision,
}

fn open(root: &File) -> Result<File, Error> {
    let fd = openat(root, LEAF, OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NONBLOCK |
        OFlags::NOFOLLOW, Mode::empty()).map_err(|e| if e == rustix::io::Errno::NOENT {
        Error::Missing
    } else { Error::Unavailable })?;
    let file = File::from(fd);
    let m = file.metadata().map_err(|_| Error::Unavailable)?;
    if !m.is_file() || m.nlink() != 1 || m.mode() & 0o022 != 0 ||
        m.uid() != rustix::process::geteuid().as_raw() { return Err(Error::Unavailable); }
    Ok(file)
}

fn receipt(root: &File) -> Result<Revision, Error> {
    let dir = root.metadata().map_err(|_| Error::Unavailable)?;
    let mut file = open(root)?;
    let meta = |f: &File| f.metadata().map(|m| stamp(&m)).map_err(|_| Error::Unavailable);
    let before = meta(&file)?;
    if before.2 > LIMIT { return Err(Error::Oversize); }
    let mut bytes = Vec::new();
    (&mut file).take(LIMIT + 1).read_to_end(&mut bytes).map_err(|_| Error::Unavailable)?;
    if bytes.len() as u64 > LIMIT { return Err(Error::Oversize); }
    if bytes.len() as u64 != before.2 || meta(&file)? != before || meta(&open(root).map_err(on_disappearance)?)? != before {
        return Err(Error::Changed);
    }
    Ok(Revision { root: (dir.dev(),dir.ino()), leaf: before, bytes })
}

fn current(anchor: &ProfileAnchor, data_dir: &Path) -> Result<Revision, Error> {
    if !anchor.app_root_matches(data_dir) { return Err(Error::Unavailable); }
    let root = anchor.try_clone_current_root().ok_or(Error::Unavailable)?;
    let r = receipt(&root)?;
    anchor.try_clone_current_root().ok_or(Error::Changed)?;
    Ok(r)
}

pub(super) fn observe(anchor: &ProfileAnchor, data_dir: &Path) -> Result<Observation, Error> {
    let revision = current(anchor, data_dir)?;
    let rows = parse(&revision.bytes)?;
    Ok(Observation { rows, revision })
}

fn parse(bytes: &[u8]) -> Result<Vec<UnknownOriginRow>, Error> {
    let records: Vec<WorkflowDefinitionRecord> = serde_json::from_slice(bytes).map_err(|_| Error::Invalid)?;
    let mut seen = HashSet::new();
    if records.iter().any(|record| !seen.insert(record.id.as_str())) {
        return Err(Error::DuplicateId);
    }
    Ok(records.into_iter().filter(|record| record.visibility == WorkflowVisibility::User)
        .map(|record| UnknownOriginRow { id: record.id, title: record.name }).collect())
}

fn on_disappearance(error: Error) -> Error {
    if error == Error::Missing { Error::Changed } else { error }
}

pub(super) fn recheck(anchor: &ProfileAnchor, data_dir: &Path, expected: &Revision) -> Result<(),Error> {
    if current(anchor,data_dir).map_err(on_disappearance)? == *expected { Ok(()) } else { Err(Error::Changed) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};
    #[test]
    fn missing_symlink_replacement_and_caps_are_not_accepted() {
        let tmp = tempfile::tempdir().unwrap();
        let root = File::open(tmp.path()).unwrap();
        let path = tmp.path().join(LEAF);
        assert!(matches!(receipt(&root),Err(Error::Missing)));
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(),0);
        fs::write(&path,b"[]").unwrap();
        let before = receipt(&root).unwrap();
        assert!(receipt(&root).unwrap() == before);
        let new = tmp.path().join("next");
        fs::write(&new,b"[]").unwrap();
        fs::rename(&new,&path).unwrap();
        assert!(receipt(&root).unwrap() != before);
        fs::rename(&path,&new).unwrap();
        symlink(&new,&path).unwrap();
        assert!(matches!(receipt(&root),Err(Error::Unavailable)));
        fs::remove_file(&path).unwrap();
        fs::hard_link(&new,&path).unwrap();
        assert!(matches!(receipt(&root),Err(Error::Unavailable)));
        fs::remove_file(&new).unwrap();
        File::options().write(true).open(path).unwrap().set_len(LIMIT+1).unwrap();
        assert!(matches!(receipt(&root),Err(Error::Oversize)));
    }
    #[test]
    fn claims_in_legacy_rows_do_not_grant_origin() {
        let input = br#"[{"id":"native","name":"My workflow","description":"","visibility":"user","definitionYaml":"author: me","createdAt":"","updatedAt":"","nativeProvenance":{"origin":"nativeUserCreate"}}]"#;
        let rows = parse(input).unwrap();
        assert_eq!(rows[0].id, "native");
        assert_eq!(rows[0].title, "My workflow");
        let document = std::str::from_utf8(input).unwrap();
        let hidden = document.replace("\"user\"", "\"dashboardHidden\"");
        assert!(parse(hidden.as_bytes()).unwrap().is_empty());
        let row = &document[1..document.len() - 1];
        assert!(matches!(parse(format!("[{row},{row}]").as_bytes()), Err(Error::DuplicateId)));
        assert_eq!(on_disappearance(Error::Missing), Error::Changed);
        assert!(matches!(parse(b"{}"),Err(Error::Invalid)));
    }
}
