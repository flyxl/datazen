//! Linux workflow run history. Cooperating writers share a stable sidecar;
//! only exact committed postimages may replace the caller’s local cache.
use super::{WorkflowRunRecord, KEEP_RUNS, MAX_BYTES};
use chrono::{DateTime, Utc};
use rustix::{
    fs::{open, openat, renameat, unlinkat, AtFlags, Mode, OFlags},
    io::Errno,
};
use std::{
    fs::{File, Metadata, TryLockError},
    io::{Read, Write},
    os::unix::fs::MetadataExt,
    path::Path,
};

const LIMIT: usize = MAX_BYTES as usize;
const IO: &str = "Workflow history is unavailable.";
const BUSY: &str = "Workflow history is busy.";
const INVALID: &str = "Workflow history has an invalid document.";
const LARGE: &str = "Workflow history exceeds the 16 MiB limit.";
const STALE: &str = "Workflow history changed before commit.";

type Revision = (u64, u64, i64, i64, i64, i64, u64);
type Result<T> = std::result::Result<T, String>;
type Latest<T> = (T, Vec<WorkflowRunRecord>);

fn err(message: &'static str) -> String {
    message.to_owned()
}

pub(crate) fn retention_error(error: String) -> datazen_ui_api::native_query_retention::Error {
    use datazen_ui_api::native_query_retention::Error;
    match error.as_str() {
        BUSY => Error::Busy,
        STALE => Error::Stale,
        _ => Error::Unavailable,
    }
}

fn revision(m: &Metadata) -> Revision {
    (
        m.dev(),
        m.ino(),
        m.mtime(),
        m.mtime_nsec(),
        m.ctime(),
        m.ctime_nsec(),
        m.len(),
    )
}

fn metadata(f: &File) -> Result<Metadata> {
    f.metadata().map_err(|_| err(IO))
}

fn directory(path: &Path) -> Result<Option<File>> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    match open(
        parent,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => {
            let file = File::from(fd);
            if metadata(&file)?.mode() & 0o022 != 0 {
                return Err(err(IO));
            }
            Ok(Some(file))
        }
        Err(Errno::NOENT) => Ok(None),
        Err(_) => Err(err(IO)),
    }
}

fn child(dir: &File, name: &Path) -> Result<Option<File>> {
    match openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => {
            let f = File::from(fd);
            let m = metadata(&f)?;
            if !m.is_file()
                || m.nlink() != 1
                || m.uid() != metadata(dir)?.uid()
                || m.mode() & 0o022 != 0
            {
                return Err(err(IO));
            }
            Ok(Some(f))
        }
        Err(Errno::NOENT) => Ok(None),
        Err(_) => Err(err(IO)),
    }
}

fn lock(dir: &File, name: &Path) -> Result<File> {
    let sidecar = name.with_added_extension("lock");
    let lock = File::from(
        openat(
            dir,
            &sidecar,
            OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )
        .map_err(|_| err(IO))?,
    );
    let m = metadata(&lock)?;
    if !m.is_file() || m.nlink() != 1 || m.mode() & 0o077 != 0 || m.uid() != metadata(dir)?.uid() {
        return Err(err(IO));
    }
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Err(err(BUSY)),
        Err(_) => return Err(err(IO)),
    }
    let current = child(dir, &sidecar)?.ok_or_else(|| err(STALE))?;
    let seen = metadata(&current)?;
    if (m.dev(), m.ino()) != (seen.dev(), seen.ino()) {
        return Err(err(STALE));
    }
    Ok(lock)
}

struct Row {
    entry: WorkflowRunRecord,
    raw: Vec<u8>,
    created: DateTime<Utc>,
}

/// This scanner indexes ranges only in already serde-validated JSON, never
/// interpreting/narrowing an unknown field's value or rewriting its bytes.
struct SpanReader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl SpanReader<'_> {
    fn peek(&mut self) -> Option<u8> {
        while self.bytes.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
        self.bytes.get(self.at).copied()
    }

    fn take(&mut self, wanted: u8) -> Result<()> {
        if self.peek() != Some(wanted) {
            return Err(err(INVALID));
        }
        self.at += 1;
        Ok(())
    }

    fn string(&mut self) -> Result<std::ops::Range<usize>> {
        self.peek();
        let start = self.at;
        self.take(b'"')?;
        while let Some(byte) = self.bytes.get(self.at).copied() {
            self.at += 1;
            if byte == b'"' {
                return Ok(start..self.at);
            }
            if byte == 92 {
                self.bytes.get(self.at).ok_or_else(|| err(INVALID))?;
                self.at += 1;
            }
        }
        Err(err(INVALID))
    }

    fn value(&mut self) -> Result<std::ops::Range<usize>> {
        let first = self.peek().ok_or_else(|| err(INVALID))?;
        let start = self.at;
        if first == b'"' {
            return self.string();
        }
        if matches!(first, b'[' | b'{') {
            let mut nesting = 0usize;
            while let Some(byte) = self.bytes.get(self.at).copied() {
                match byte {
                    b'"' => {
                        self.string()?;
                        continue;
                    }
                    b'[' | b'{' => nesting += 1,
                    b']' | b'}' => {
                        nesting = nesting.checked_sub(1).ok_or_else(|| err(INVALID))?;
                        if nesting == 0 {
                            self.at += 1;
                            return Ok(start..self.at);
                        }
                    }
                    _ => {}
                }
                self.at += 1;
            }
            return Err(err(INVALID));
        }
        while self
            .bytes
            .get(self.at)
            .is_some_and(|b| !b.is_ascii_whitespace() && !matches!(*b, b',' | b']' | b'}'))
        {
            self.at += 1;
        }
        if start == self.at {
            return Err(err(INVALID));
        }
        Ok(start..self.at)
    }
}

fn read_rows(source: &File) -> Result<(Revision, Vec<Row>)> {
    let before = revision(&metadata(source)?);
    if before.6 > LIMIT as u64 {
        return Err(err(LARGE));
    }
    let mut raw = Vec::new();
    source
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut raw)
        .map_err(|_| err(IO))?;
    if raw.len() > LIMIT {
        return Err(err(LARGE));
    }
    if before != revision(&metadata(source)?) || before.6 != raw.len() as u64 {
        return Err(err(STALE));
    }
    let entries: Vec<WorkflowRunRecord> = serde_json::from_slice(&raw).map_err(|_| err(INVALID))?;
    let mut ids = std::collections::HashSet::new();
    let mut scanner = SpanReader { bytes: &raw, at: 0 };
    scanner.take(b'[')?;
    let mut rows = Vec::with_capacity(entries.len());
    for (index, entry) in entries.into_iter().enumerate() {
        if entry.id.is_empty() || !ids.insert(entry.id.clone()) {
            return Err(err(INVALID));
        }
        if index != 0 {
            scanner.take(b',')?;
        }
        let range = scanner.value()?;
        let created = DateTime::parse_from_rfc3339(&entry.created_at)
            .map_err(|_| err(INVALID))?
            .with_timezone(&Utc);
        rows.push(Row {
            entry,
            raw: raw[range].to_vec(),
            created,
        });
    }
    scanner.take(b']')?;
    if scanner.peek().is_some() {
        return Err(err(INVALID));
    }
    Ok((before, rows))
}

fn named(path: &Path) -> Result<&Path> {
    path.file_name().map(Path::new).ok_or_else(|| err(IO))
}

pub(super) fn read(path: &Path) -> Result<Vec<WorkflowRunRecord>> {
    let Some(dir) = directory(path)? else {
        return Ok(Vec::new());
    };
    match child(&dir, named(path)?)? {
        None => Ok(Vec::new()),
        Some(file) => Ok(read_rows(&file)?
            .1
            .into_iter()
            .map(|row| row.entry)
            .collect()),
    }
}

fn exact(dir: &File, name: &Path, before: Option<Revision>) -> Result<()> {
    let current = child(dir, name)?
        .as_ref()
        .map(|f| metadata(f).map(|m| revision(&m)))
        .transpose()?;
    if current == before {
        Ok(())
    } else {
        Err(err(STALE))
    }
}

fn transaction<T>(
    path: &Path,
    change: impl FnOnce(&mut Vec<Row>) -> Result<(T, bool)>,
) -> Result<Latest<T>> {
    transaction_with(path, change, || Ok(()))
}

fn transaction_with<T>(
    path: &Path,
    change: impl FnOnce(&mut Vec<Row>) -> Result<(T, bool)>,
    before_commit: impl FnOnce() -> Result<()>,
) -> Result<Latest<T>> {
    anchored_transaction(path, None, change, before_commit)
}

fn same_directory(expected: &File, actual: &File) -> Result<()> {
    let (expected, actual) = (metadata(expected)?, metadata(actual)?);
    if (expected.dev(), expected.ino()) == (actual.dev(), actual.ino()) {
        Ok(())
    } else {
        Err(err(STALE))
    }
}

fn check_configured_directory(path: &Path, expected: &File) -> Result<()> {
    same_directory(expected, &directory(path)?.ok_or_else(|| err(STALE))?)
}

fn anchored_transaction<T>(
    path: &Path,
    reviewed_parent: Option<&File>,
    change: impl FnOnce(&mut Vec<Row>) -> Result<(T, bool)>,
    before_commit: impl FnOnce() -> Result<()>,
) -> Result<Latest<T>> {
    let dir = directory(path)?.ok_or_else(|| err(IO))?;
    let name = named(path)?;
    if let Some(reviewed) = reviewed_parent {
        same_directory(reviewed, &dir)?;
        check_configured_directory(path, &dir)?;
    }
    let _lock = lock(&dir, name)?;
    if reviewed_parent.is_some() {
        check_configured_directory(path, &dir)?;
    }
    let (before, mut rows) = match child(&dir, name)?.as_ref() {
        Some(file) => {
            let (before, found) = read_rows(file)?;
            (Some(before), found)
        }
        None => (None, Vec::new()),
    };
    let (value, changed) = change(&mut rows)?;
    exact(&dir, name, before)?;
    if !changed {
        // The retained cache may predate a cooperating writer. Adopt the
        // validated current postimage without replacing the history file.
        let current_dir = directory(path)?.ok_or_else(|| err(STALE))?;
        let (opened, current) = (metadata(&dir)?, metadata(&current_dir)?);
        if (opened.dev(), opened.ino()) != (current.dev(), current.ino()) {
            return Err(err(STALE));
        }
        return Ok((value, rows.into_iter().map(|row| row.entry).collect()));
    }
    let len = rows
        .iter()
        .try_fold(2 + rows.len().saturating_sub(1), |n, row| {
            n.checked_add(row.raw.len())
        })
        .ok_or_else(|| err(LARGE))?;
    if len > LIMIT {
        return Err(err(LARGE));
    }
    let leaf = format!(".workflow-history-stage-{}", uuid::Uuid::new_v4());
    let stage = Path::new(&leaf);
    let mut staged = File::from(
        openat(
            &dir,
            stage,
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )
        .map_err(|_| err(IO))?,
    );
    let m = metadata(&staged)?;
    let owns_stage = || {
        child(&dir, stage)
            .ok()
            .flatten()
            .and_then(|f| f.metadata().ok())
            .is_some_and(|got| (got.dev(), got.ino()) == (m.dev(), m.ino()))
    };
    let commit = (|| {
        staged.write_all(b"[").map_err(|_| err(IO))?;
        for (i, row) in rows.iter().enumerate() {
            if i != 0 {
                staged.write_all(b",").map_err(|_| err(IO))?;
            }
            staged.write_all(&row.raw).map_err(|_| err(IO))?;
        }
        staged.write_all(b"]").map_err(|_| err(IO))?;
        staged.sync_all().map_err(|_| err(IO))?;
        exact(&dir, name, before)?;
        if !owns_stage() {
            return Err(err(STALE));
        }
        let current_dir = directory(path)?.ok_or_else(|| err(STALE))?;
        let (old_parent, next_parent) = (metadata(&dir)?, metadata(&current_dir)?);
        if (old_parent.dev(), old_parent.ino()) != (next_parent.dev(), next_parent.ino()) {
            return Err(err(STALE));
        }
        before_commit()?;
        renameat(&dir, stage, &dir, name).map_err(|_| err(IO))
    })();
    if commit.is_err() && owns_stage() {
        let _ = unlinkat(&dir, stage, AtFlags::empty());
    }
    commit?;
    Ok((value, rows.into_iter().map(|row| row.entry).collect()))
}

pub(super) fn record(path: &Path, entry: WorkflowRunRecord) -> Result<Latest<String>> {
    transaction(path, |rows| {
        let raw = serde_json::to_vec(&entry).map_err(|_| err(INVALID))?;
        let own_size = raw.len().checked_add(2).ok_or_else(|| err(LARGE))?;
        if own_size > LIMIT {
            return Err(err(LARGE));
        }
        if rows.iter().any(|row| row.entry.id == entry.id) {
            return Err(err(INVALID));
        }
        let created = DateTime::parse_from_rfc3339(&entry.created_at)
            .map_err(|_| err(INVALID))?
            .with_timezone(&Utc);
        let id = entry.id.clone();
        let mut bytes = own_size;
        let newest_count = rows
            .iter()
            .rev()
            .take(KEEP_RUNS - 1)
            .take_while(|row| {
                let Some(next) = bytes.checked_add(row.raw.len() + 1) else {
                    return false;
                };
                if next > LIMIT {
                    return false;
                }
                bytes = next;
                true
            })
            .count();
        rows.drain(..rows.len() - newest_count);
        rows.push(Row {
            entry,
            raw,
            created,
        });
        Ok((id, true))
    })
}

pub(super) fn retain(path: &Path, cutoff: Option<DateTime<Utc>>) -> Result<Latest<usize>> {
    transaction(path, |rows| {
        let before = rows.len();
        rows.retain(|row| cutoff.is_some_and(|cutoff| row.created >= cutoff));
        let removed = before - rows.len();
        Ok((removed, removed != 0))
    })
}

/// Process-local, single-use review. The later actor must own expiry/nonce
/// and UI ownership; do not expose this object through a mounted callback.
pub(crate) struct WorkflowRetentionReview {
    parent: File,
    path: std::path::PathBuf,
    cutoff: Option<DateTime<Utc>>,
    digest: [u8; 32],
    count: usize,
}

impl WorkflowRetentionReview {
    pub(crate) fn count(&self) -> usize {
        self.count
    }
    pub(crate) fn cutoff(&self) -> Option<DateTime<Utc>> {
        self.cutoff
    }

    pub(crate) fn directory_identity(&self) -> Result<(u64, u64)> {
        let identity = metadata(&self.parent)?;
        Ok((identity.dev(), identity.ino()))
    }

    pub(crate) fn verify_current(&self) -> Result<()> {
        let latest = preview(&self.path, self.cutoff)?;
        if self.directory_identity()? != latest.directory_identity()?
            || (self.digest, self.count) != (latest.digest, latest.count)
        {
            return Err(err(STALE));
        }
        Ok(())
    }
}

fn digest_candidates(rows: &[Row], cutoff: Option<DateTime<Utc>>) -> ([u8; 32], usize) {
    use sha2::{Digest, Sha256};
    let mut candidates: Vec<_> = rows
        .iter()
        .filter(|row| cutoff.is_none_or(|cutoff| row.created < cutoff))
        .collect();
    candidates.sort_unstable_by(|a, b| a.entry.id.cmp(&b.entry.id));
    let count = candidates.len();
    let mut hash = Sha256::new();
    hash.update(b"datazen-native-workflow-retention-review-v1");
    hash.update((count as u64).to_be_bytes());
    for row in candidates {
        let id = row.entry.id.as_bytes();
        hash.update((id.len() as u64).to_be_bytes());
        hash.update(id);
        hash.update((row.raw.len() as u64).to_be_bytes());
        hash.update(&row.raw);
    }
    (hash.finalize().into(), count)
}

pub(super) fn preview(
    path: &Path,
    cutoff: Option<DateTime<Utc>>,
) -> Result<WorkflowRetentionReview> {
    let parent = directory(path)?.ok_or_else(|| err(IO))?;
    let name = named(path)?;
    check_configured_directory(path, &parent)?;
    let (revision, rows) = match child(&parent, name)? {
        Some(file) => {
            let (revision, rows) = read_rows(&file)?;
            (Some(revision), rows)
        }
        None => (None, Vec::new()),
    };
    let (digest, count) = digest_candidates(&rows, cutoff);
    exact(&parent, name, revision)?;
    check_configured_directory(path, &parent)?;
    Ok(WorkflowRetentionReview {
        parent,
        path: path.to_owned(),
        cutoff,
        digest,
        count,
    })
}

pub(super) fn commit(
    path: &Path,
    review: WorkflowRetentionReview,
) -> Result<(usize, Option<Vec<WorkflowRunRecord>>)> {
    if path != review.path.as_path() {
        return Err(err(STALE));
    }
    if review.count == 0 {
        return Ok((0, None));
    }
    let (count, latest) = anchored_transaction(
        path,
        Some(&review.parent),
        |rows| {
            if digest_candidates(rows, review.cutoff) != (review.digest, review.count) {
                return Err(err(STALE));
            }
            rows.retain(|row| review.cutoff.is_some_and(|cutoff| row.created >= cutoff));
            Ok((review.count, true))
        },
        || Ok(()),
    )?;
    Ok((count, Some(latest)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow_run_history::FileWorkflowRunHistory;
    use std::fs;

    fn fixture_row(id: &str, stamp: &str) -> String {
        format!(
            r#"{{"id":"{id}","workflowId":"owned","workflowName":"Owned fixture","variables":{{}},"result":{{"success":true,"finalOutput":"","steps":[],"totalTimeMs":1}},"createdAt":"{stamp}","opaque":{{"integer":18446744073709551617,"fraction":0.12345678901234567890123456789}}}}"#
        )
    }

    #[test]
    fn reviewed_workflow_cleanup_is_read_only_until_exact_confirm() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("workflow-run-history.json");
        let cutoff = DateTime::parse_from_rfc3339("2020-04-01T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let old = fixture_row("old", "2020-04-01T07:59:59+08:00");
        let equal = fixture_row("equal", "2020-04-01T08:00:00+08:00");
        let initial = format!("[{old},{equal}]");
        fs::write(&path, &initial).unwrap();
        let host = FileWorkflowRunHistory::open(&path);
        let reviewed = host.preview_retention(Some(cutoff)).unwrap();
        assert_eq!(reviewed.cutoff(), Some(cutoff));
        assert_eq!(reviewed.count(), 1);
        let before = revision(&fs::metadata(&path).unwrap());
        drop(reviewed);
        assert_eq!(fs::read_to_string(&path).unwrap(), initial);
        assert_eq!(revision(&fs::metadata(&path).unwrap()), before);
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);

        let review = host.preview_retention(Some(cutoff)).unwrap();
        let changed = format!("[{},{}]", old.replace("Owned fixture", "Peer edit"), equal);
        fs::write(&path, &changed).unwrap();
        assert_eq!(host.commit_retention(review).unwrap_err(), STALE);
        assert_eq!(fs::read_to_string(&path).unwrap(), changed);
        assert_eq!(
            host.get("old").unwrap().unwrap().workflow_name,
            "Owned fixture"
        );

        let review = host.preview_retention(Some(cutoff)).unwrap();
        let peer = FileWorkflowRunHistory::open(&path);
        let source: WorkflowRunRecord = serde_json::from_str(&equal).unwrap();
        let newer = peer
            .record(source.workflow_id, source.workflow_name, source.result)
            .unwrap();
        assert_eq!(host.commit_retention(review).unwrap(), 1);
        let result = fs::read_to_string(&path).unwrap();
        assert!(result.contains(&equal));
        assert!(!result.contains("Peer edit"));
        let reopened = FileWorkflowRunHistory::open(&path);
        let ids: Vec<_> = reopened
            .list()
            .unwrap()
            .into_iter()
            .map(|row| row.id)
            .collect();
        assert_eq!(ids, [newer, "equal".to_owned()]);
    }

    #[test]
    fn reviewed_workflow_clear_rejects_replaced_root_before_creating_lock() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("profile");
        fs::create_dir(&directory).unwrap();
        let path = directory.join("workflow-run-history.json");
        let source = format!("[{}]", fixture_row("old", "2020-04-01T00:00:00Z"));
        fs::write(&path, &source).unwrap();
        let review = preview(&path, None).unwrap();
        assert_eq!(review.count(), 1);
        assert_eq!(review.cutoff(), None);
        let old = root.path().join("previous");
        fs::rename(&directory, &old).unwrap();
        fs::create_dir(&directory).unwrap();
        fs::write(&path, &source).unwrap();
        assert_eq!(commit(&path, review).unwrap_err(), STALE);
        assert_eq!(fs::read_to_string(&path).unwrap(), source);
        assert_eq!(
            fs::read_to_string(old.join("workflow-run-history.json")).unwrap(),
            source
        );
        assert_eq!(fs::read_dir(directory).unwrap().count(), 1);
        assert_eq!(fs::read_dir(old).unwrap().count(), 1);
    }

    #[test]
    fn actual_writers_share_latest_workflow_history_without_reencoding_survivors() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("workflow-run-history.json");
        let definitions = root.path().join("workflows.json");
        let query = root.path().join("query-history.json");
        let settings = root.path().join("settings.json");
        for sibling in [&definitions, &query, &settings] {
            fs::write(sibling, b"protected").unwrap();
        }
        let old = fixture_row("old", "2020-04-01T07:59:59+08:00");
        let equal = fixture_row("equal", "2020-04-01T08:00:00+08:00");
        fs::write(&path, format!("[{old},{equal}]")).unwrap();
        let first = FileWorkflowRunHistory::open(&path);
        let peer = FileWorkflowRunHistory::open(&path);
        let source: WorkflowRunRecord = serde_json::from_str(&equal).unwrap();
        let next = peer
            .record(source.workflow_id, source.workflow_name, source.result)
            .unwrap();
        let after_peer = fs::read_to_string(&path).unwrap();
        assert!(after_peer.contains(&equal));
        assert!(after_peer.contains(&old));
        let dir = directory(&path).unwrap().unwrap();
        let sidecar = lock(&dir, named(&path).unwrap()).unwrap();
        assert_eq!(first.clear().unwrap_err(), BUSY);
        assert_eq!(
            first.retain_before("2020-04-01T00:00:00Z").unwrap_err(),
            BUSY
        );
        assert_eq!(first.list().unwrap().len(), 2);
        drop(sidecar);
        assert_eq!(fs::read_to_string(&path).unwrap(), after_peer);
        assert!(transaction_with(
            &path,
            |rows| {
                rows.clear();
                Ok(((), true))
            },
            || Err(err(IO))
        )
        .is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), after_peer);
        assert!(!fs::read_dir(root.path()).unwrap().any(|entry| {
            entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".workflow-history-stage-")
        }));
        assert_eq!(first.retain_before("2020-04-01T00:00:00Z").unwrap(), 1);
        let after = fs::read_to_string(&path).unwrap();
        assert!(!after.contains(&old));
        assert!(after.contains(&equal));
        let restart = FileWorkflowRunHistory::open(&path);
        let ids: Vec<_> = restart
            .list()
            .unwrap()
            .into_iter()
            .map(|row| row.id)
            .collect();
        assert_eq!(ids, [next, "equal".to_owned()]);

        // The previously stale peer clear observes and clears the latest file.
        peer.clear().unwrap();
        let empty = revision(&fs::metadata(&path).unwrap());
        peer.clear().unwrap();
        assert_eq!(revision(&fs::metadata(&path).unwrap()), empty);
        assert!(FileWorkflowRunHistory::open(&path)
            .list()
            .unwrap()
            .is_empty());
        for sibling in [definitions, query, settings] {
            assert_eq!(fs::read(sibling).unwrap(), b"protected");
        }
    }

    #[test]
    fn local_clear_after_peer_clear_adopts_latest_without_replacing_file() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("workflow-run-history.json");
        let row = fixture_row("old", "2020-04-01T00:00:00Z");
        fs::write(&path, format!("[{row}]")).unwrap();
        let local = FileWorkflowRunHistory::open(&path);
        let peer = FileWorkflowRunHistory::open(&path);
        peer.clear().unwrap();
        let committed = revision(&fs::metadata(&path).unwrap());
        let bytes = fs::read(&path).unwrap();
        assert_eq!(local.list().unwrap().len(), 1);
        assert!(local.get("old").unwrap().is_some());
        local.clear().unwrap();
        assert!(local.list().unwrap().is_empty());
        assert!(local.get("old").unwrap().is_none());
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert_eq!(revision(&fs::metadata(&path).unwrap()), committed);
    }

    #[test]
    fn oversized_workflow_history_opens_unavailable_and_refuses_all_writes() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("workflow-run-history.json");
        let file = fs::File::create(&path).unwrap();
        file.set_len(MAX_BYTES + 1).unwrap();
        let before = revision(&file.metadata().unwrap());
        let store = FileWorkflowRunHistory::open(&path);
        assert_eq!(store.list().unwrap_err(), LARGE);
        assert_eq!(store.clear().unwrap_err(), LARGE);
        assert_eq!(revision(&file.metadata().unwrap()), before);
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }
}
