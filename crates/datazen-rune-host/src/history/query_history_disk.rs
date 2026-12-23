//! Unix query-history transactions. Cooperating writers share a stable sidecar;
//! only exact committed postimages may replace the caller’s local cache.
use super::{HistoryError, QueryHistoryEntry, KEEP};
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

#[cfg(unix)]
pub(crate) mod toolbar_clear_review;

const LIMIT: usize = 32 * 1024 * 1024;
const IO: &str = "Query history is unavailable.";
const BUSY: &str = "Query history is busy.";
const INVALID: &str = "Query history has an invalid document.";
const LARGE: &str = "Query history exceeds the 32 MiB limit.";
const STALE: &str = "Query history changed before commit.";

type Revision = (u64, u64, i64, i64, i64, i64, u64);
type Result<T> = std::result::Result<T, HistoryError>;
type Committed<T> = (T, Option<Vec<QueryHistoryEntry>>);

fn err(message: &'static str) -> HistoryError {
    HistoryError::new(message)
}

pub(super) fn retention_error(
    error: HistoryError,
) -> datazen_ui_api::native_query_retention::Error {
    use datazen_ui_api::native_query_retention::Error;
    match error.message.as_str() {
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
    entry: QueryHistoryEntry,
    raw: Vec<u8>,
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
    if raw.iter().all(u8::is_ascii_whitespace) {
        return Ok((before, Vec::new()));
    }
    let entries: Vec<QueryHistoryEntry> = serde_json::from_slice(&raw).map_err(|_| err(INVALID))?;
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
        rows.push(Row {
            entry,
            raw: raw[range].to_vec(),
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

pub(super) fn read(path: &Path) -> Result<Vec<QueryHistoryEntry>> {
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
) -> Result<Committed<T>> {
    transaction_with(path, change, || Ok(()))
}

fn transaction_with<T>(
    path: &Path,
    change: impl FnOnce(&mut Vec<Row>) -> Result<(T, bool)>,
    before_commit: impl FnOnce() -> Result<()>,
) -> Result<Committed<T>> {
    anchored_transaction(path, None, |_, rows| change(rows), before_commit)
}

fn same_parent(expected: &File, actual: &File) -> Result<()> {
    let (expected, actual) = (metadata(expected)?, metadata(actual)?);
    if (expected.dev(), expected.ino()) == (actual.dev(), actual.ino()) {
        Ok(())
    } else {
        Err(err(STALE))
    }
}

fn current_parent(path: &Path, expected: &File) -> Result<()> {
    same_parent(expected, &directory(path)?.ok_or_else(|| err(STALE))?)
}

fn anchored_transaction<T>(
    path: &Path,
    reviewed_parent: Option<&File>,
    change: impl FnOnce(&File, &mut Vec<Row>) -> Result<(T, bool)>,
    before_commit: impl FnOnce() -> Result<()>,
) -> Result<Committed<T>> {
    anchored_transaction_with_revision(
        path,
        reviewed_parent,
        |dir, _, rows| change(dir, rows),
        before_commit,
    )
}

fn anchored_transaction_with_revision<T, Authorization>(
    path: &Path,
    reviewed_parent: Option<&File>,
    change: impl FnOnce(&File, Option<Revision>, &mut Vec<Row>) -> Result<(T, bool)>,
    before_commit: impl FnOnce() -> Result<Authorization>,
) -> Result<Committed<T>> {
    let dir = directory(path)?.ok_or_else(|| err(IO))?;
    let name = named(path)?;
    if let Some(reviewed) = reviewed_parent {
        // Reject an already replaced profile before creating a sidecar. Any
        // concurrent exchange after this still cannot redirect the anchored
        // open into the replacement directory; recheck before proceeding.
        same_parent(reviewed, &dir)?;
        current_parent(path, &dir)?;
    }
    let _lock = lock(&dir, name)?;
    if reviewed_parent.is_some() {
        current_parent(path, &dir)?;
    }
    let (before, mut rows) = match child(&dir, name)?.as_ref() {
        Some(file) => {
            let (before, found) = read_rows(file)?;
            (Some(before), found)
        }
        None => (None, Vec::new()),
    };
    let (value, changed) = change(&dir, before, &mut rows)?;
    exact(&dir, name, before)?;
    if !changed {
        return Ok((value, None));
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
    let leaf = format!(".query-history-stage-{}", uuid::Uuid::new_v4());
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
        let authorization = before_commit()?;
        let renamed = renameat(&dir, stage, &dir, name).map_err(|_| err(IO));
        drop(authorization);
        renamed
    })();
    if commit.is_err() && owns_stage() {
        let _ = unlinkat(&dir, stage, AtFlags::empty());
    }
    commit?;
    Ok((value, Some(rows.into_iter().map(|row| row.entry).collect())))
}

fn rewrite_outcome(old: &[u8], entry: &QueryHistoryEntry) -> Result<Vec<u8>> {
    // JSON values are encoded only for fields the repeat operation owns.
    // The retained ID, SQL and every opaque sibling remain original bytes.
    let fields = [
        ("executedAt", serde_json::to_vec(&entry.executed_at)),
        (
            "executionTimeMs",
            serde_json::to_vec(&entry.execution_time_ms),
        ),
        ("rowsAffected", serde_json::to_vec(&entry.rows_affected)),
        ("success", serde_json::to_vec(&entry.success)),
        ("errorMessage", serde_json::to_vec(&entry.error_message)),
    ];
    let mut replacements = Vec::new();
    for (name, bytes) in fields {
        replacements.push((name, Some(bytes.map_err(|_| err(IO))?)));
    }
    let mut scan = SpanReader { bytes: old, at: 0 };
    scan.take(b'{')?;
    let mut out = Vec::new();
    let mut cursor = 0usize;
    while scan.peek() != Some(b'}') {
        let name = scan.string()?;
        let name: String = serde_json::from_slice(&old[name]).map_err(|_| err(INVALID))?;
        scan.take(b':')?;
        let span = scan.value()?;
        if let Some((_, replacement)) = replacements.iter_mut().find(|(key, _)| *key == name) {
            out.extend_from_slice(&old[cursor..span.start]);
            out.extend(replacement.take().ok_or_else(|| err(INVALID))?);
            cursor = span.end;
        }
        if scan.peek() != Some(b',') {
            break;
        }
        scan.take(b',')?;
    }
    scan.take(b'}')?;
    let close = scan.at - 1;
    out.extend_from_slice(&old[cursor..close]);
    for (key, value) in replacements {
        if let Some(value) = value {
            out.extend_from_slice(b",");
            out.extend(serde_json::to_vec(key).map_err(|_| err(IO))?);
            out.extend_from_slice(b":");
            out.extend(value);
        }
    }
    out.extend_from_slice(&old[close..]);
    Ok(out)
}

pub(super) fn add(path: &Path, mut entry: QueryHistoryEntry) -> Result<Committed<()>> {
    transaction(path, |rows| {
        let comparable = rows.iter().rposition(|row| {
            row.entry.connection_id == entry.connection_id
                && row.entry.database == entry.database
                && row.entry.schema == entry.schema
        });
        let raw = if let Some(index) =
            comparable.filter(|&i| rows[i].entry.sql.trim() == entry.sql.trim())
        {
            let old = rows.remove(index);
            entry.id = old.entry.id;
            entry.sql = old.entry.sql;
            rewrite_outcome(&old.raw, &entry)?
        } else {
            if entry.id.is_empty() || rows.iter().any(|row| row.entry.id == entry.id) {
                return Err(err(INVALID));
            }
            serde_json::to_vec(&entry).map_err(|_| err(IO))?
        };
        rows.push(Row { entry, raw });
        let overflow = rows.len().saturating_sub(KEEP);
        if overflow != 0 {
            rows.drain(..overflow);
        }
        Ok(((), true))
    })
}

pub(super) fn delete(path: &Path, id: &str) -> Result<Committed<u64>> {
    transaction(path, |rows| {
        let before = rows.len();
        rows.retain(|row| row.entry.id != id);
        let removed = (before - rows.len()) as u64;
        Ok((removed, removed != 0))
    })
}

pub(super) fn purge(path: &Path, cutoff: Option<DateTime<Utc>>) -> Result<Committed<u64>> {
    transaction(path, |rows| {
        let before = rows.len();
        rows.retain(|row| cutoff.is_some_and(|time| row.entry.executed_at >= time));
        let removed = (before - rows.len()) as u64;
        Ok((removed, removed != 0))
    })
}

pub(super) fn clear_scope(
    path: &Path,
    connection_id: Option<&str>,
    database: Option<&str>,
) -> Result<Committed<u64>> {
    transaction(path, |rows| {
        let before = rows.len();
        rows.retain(|row| {
            let in_connection =
                connection_id.is_none_or(|connection| row.entry.connection_id != connection);
            let in_database = database.is_none_or(|name| row.entry.database != name);
            in_connection || in_database
        });
        let removed = (before - rows.len()) as u64;
        Ok((removed, removed != 0))
    })
}

/// Process-local review. No Clone or public fields; the worker must still own
/// its epoch, expiration, and opaque command token. Dropping this is Cancel.
pub(crate) struct QueryRetentionReview {
    parent: File,
    path: std::path::PathBuf,
    cutoff: Option<DateTime<Utc>>,
    digest: [u8; 32],
    count: u64,
}

impl QueryRetentionReview {
    pub(crate) fn count(&self) -> u64 {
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
        let latest = preview_retention(&self.path, self.cutoff)?;
        if self.directory_identity()? != latest.directory_identity()?
            || (self.digest, self.count) != (latest.digest, latest.count)
        {
            return Err(err(STALE));
        }
        Ok(())
    }
}

fn candidate_digest(rows: &[Row], cutoff: Option<DateTime<Utc>>) -> ([u8; 32], u64) {
    use sha2::{Digest, Sha256};
    let mut candidates: Vec<_> = rows
        .iter()
        .filter(|row| cutoff.is_none_or(|cutoff| row.entry.executed_at < cutoff))
        .collect();
    candidates.sort_unstable_by(|a, b| a.entry.id.cmp(&b.entry.id));
    let count = candidates.len() as u64;
    let mut hash = Sha256::new();
    hash.update(b"datazen-native-query-retention-review-v1");
    hash.update(count.to_be_bytes());
    for row in candidates {
        let id = row.entry.id.as_bytes();
        hash.update((id.len() as u64).to_be_bytes());
        hash.update(id);
        hash.update((row.raw.len() as u64).to_be_bytes());
        hash.update(&row.raw);
    }
    (hash.finalize().into(), count)
}

pub(super) fn preview_retention(
    path: &Path,
    cutoff: Option<DateTime<Utc>>,
) -> Result<QueryRetentionReview> {
    // A read-only coherent snapshot; no sidecar or staging file on preview.
    // An atomic replacement or in-place edit during parsing invalidates it.
    let parent = directory(path)?.ok_or_else(|| err(IO))?;
    let name = named(path)?;
    current_parent(path, &parent)?;
    let (before, rows) = match child(&parent, name)? {
        Some(file) => {
            let (before, rows) = read_rows(&file)?;
            (Some(before), rows)
        }
        None => (None, Vec::new()),
    };
    let (digest, count) = candidate_digest(&rows, cutoff);
    exact(&parent, name, before)?;
    current_parent(path, &parent)?;
    Ok(QueryRetentionReview {
        parent,
        path: path.to_owned(),
        cutoff,
        digest,
        count,
    })
}

pub(super) fn commit_retention(
    path: &Path,
    review: QueryRetentionReview,
) -> Result<Committed<u64>> {
    if path != review.path.as_path() {
        return Err(err(STALE));
    }
    // Zero means there is nothing to confirm, even if older rows later arrive.
    if review.count == 0 {
        return Ok((0, None));
    }
    anchored_transaction(
        path,
        Some(&review.parent),
        |dir, rows| {
            same_parent(&review.parent, dir)?;
            if candidate_digest(rows, review.cutoff) != (review.digest, review.count) {
                return Err(err(STALE));
            }
            rows.retain(|row| {
                review
                    .cutoff
                    .is_some_and(|cutoff| row.entry.executed_at >= cutoff)
            });
            Ok((review.count, review.count != 0))
        },
        || Ok(()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::FileQueryHistory;
    use datazen::history::QueryHistoryRepository;
    use std::fs;

    fn row(id: &str, sql: &str, connection: &str, at: i64) -> QueryHistoryEntry {
        QueryHistoryEntry {
            id: id.into(),
            connection_id: connection.into(),
            database: "main".into(),
            schema: None,
            sql: sql.into(),
            executed_at: DateTime::from_timestamp(at, 0).unwrap(),
            execution_time_ms: 12,
            rows_affected: Some(1),
            success: true,
            error_message: None,
        }
    }

    #[test]
    fn retention_preview_cancel_and_zero_never_create_a_sidecar() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("query-history.json");
        let unrelated = root.path().join("other");
        fs::write(&unrelated, b"unchanged").unwrap();
        let cutoff = DateTime::from_timestamp(2, 0).unwrap();
        let empty = preview_retention(&path, Some(cutoff)).unwrap();
        assert_eq!(empty.count(), 0);
        assert_eq!(commit_retention(&path, empty).unwrap().0, 0);
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);

        let bytes = serde_json::to_vec(&[row("old", "SELECT 1", "scope", 1)]).unwrap();
        fs::write(&path, &bytes).unwrap();
        let before = revision(&fs::metadata(&path).unwrap());
        let canceled = preview_retention(&path, Some(cutoff)).unwrap();
        assert_eq!(canceled.count(), 1);
        drop(canceled);
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 2);
        assert!(!path.with_added_extension("lock").exists());
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert_eq!(revision(&fs::metadata(&path).unwrap()), before);
        assert_eq!(fs::read(unrelated).unwrap(), b"unchanged");
    }

    #[test]
    fn reviewed_retention_rejects_changed_old_candidates_without_publishing() {
        for (id, sql, at) in [("old", "SELECT 1", 0), ("added-old", "SELECT 2", 1)] {
            let root = tempfile::tempdir().unwrap();
            let path = root.path().join("query-history.json");
            let host = FileQueryHistory::open(&path).unwrap();
            let peer = FileQueryHistory::open(&path).unwrap();
            let cutoff = DateTime::from_timestamp(2, 0).unwrap();
            futures_executor::block_on(async {
                host.add(row("old", "SELECT 1", "scope", 1)).await.unwrap();
                let review = host.preview_query_retention(Some(cutoff)).unwrap();
                assert_eq!(review.cutoff(), Some(cutoff));
                assert_eq!(review.count(), 1);

                // Same SQL in the same scope edits the existing row and keeps
                // its ID; a different SQL adds another strictly old candidate.
                peer.add(row(id, sql, "scope", at)).await.unwrap();
                let before = fs::read(&path).unwrap();
                let exact_before = revision(&fs::metadata(&path).unwrap());
                let HistoryError { message } = host.commit_query_retention(review).unwrap_err();
                assert_eq!(message, STALE);
                assert_eq!(fs::read(&path).unwrap(), before);
                assert_eq!(revision(&fs::metadata(&path).unwrap()), exact_before);
                let cached = host.recent(10, None, None, None).await.unwrap();
                assert_eq!(cached.len(), 1);
                assert_eq!(
                    cached[0].executed_at,
                    DateTime::from_timestamp(1, 0).unwrap()
                );
                assert_eq!(read(&path).unwrap().last().unwrap().id, id);
            });
        }
    }

    #[test]
    fn reviewed_retention_cancel_and_busy_preserve_then_fresh_review_merges_newer_only() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("query-history.json");
        let host = FileQueryHistory::open(&path).unwrap();
        let peer = FileQueryHistory::open(&path).unwrap();
        let cutoff = DateTime::from_timestamp(2, 0).unwrap();
        futures_executor::block_on(async {
            host.add(row("old", "SELECT 1", "scope", 1)).await.unwrap();
            let original = fs::read(&path).unwrap();
            let initial = revision(&fs::metadata(&path).unwrap());
            drop(host.preview_query_retention(Some(cutoff)).unwrap());
            let busy = host.preview_query_retention(Some(cutoff)).unwrap();
            let dir = directory(&path).unwrap().unwrap();
            let held = lock(&dir, named(&path).unwrap()).unwrap();
            let HistoryError { message } = host.commit_query_retention(busy).unwrap_err();
            assert_eq!(message, BUSY);
            drop(held);
            assert_eq!(fs::read(&path).unwrap(), original);
            assert_eq!(revision(&fs::metadata(&path).unwrap()), initial);
            let accepted = host.preview_query_retention(Some(cutoff)).unwrap();
            peer.add(row("equal", "SELECT 2", "scope", 2))
                .await
                .unwrap();
            peer.add(row("newer", "SELECT 3", "scope", 3))
                .await
                .unwrap();
            assert_eq!(host.commit_query_retention(accepted).unwrap(), 1);
            let reopened = FileQueryHistory::open(&path).unwrap();
            for history in [&host, &reopened] {
                let ids: Vec<_> = history
                    .recent(10, None, None, None)
                    .await
                    .unwrap()
                    .into_iter()
                    .map(|row| row.id)
                    .collect();
                assert_eq!(ids, ["equal", "newer"]);
            }
        });
    }

    #[test]
    fn reviewed_retention_rejects_replaced_profile_even_for_identical_history_bytes() {
        let root = tempfile::tempdir().unwrap();
        let profile = root.path().join("profile");
        fs::create_dir(&profile).unwrap();
        let path = profile.join("query-history.json");
        add(&path, row("old", "SELECT 1", "scope", 1)).unwrap();
        let before = fs::read(&path).unwrap();
        let review =
            preview_retention(&path, Some(DateTime::from_timestamp(2, 0).unwrap())).unwrap();
        let old_profile = root.path().join("old-profile");
        fs::rename(&profile, &old_profile).unwrap();
        fs::create_dir(&profile).unwrap();
        fs::write(&path, &before).unwrap();
        let sibling = profile.join("keep");
        fs::write(&sibling, b"untouched").unwrap();
        let result = commit_retention(&path, review);
        let HistoryError { message } = result.unwrap_err();
        assert_eq!(message, STALE);
        assert_eq!(fs::read(&path).unwrap(), before);
        assert_eq!(
            fs::read(old_profile.join("query-history.json")).unwrap(),
            before
        );
        assert_eq!(fs::read(sibling).unwrap(), b"untouched");
        assert!(!path.with_added_extension("lock").exists());
        assert_eq!(fs::read_dir(profile).unwrap().count(), 2);
    }

    #[test]
    fn exact_cutoff_preserves_equal_and_peer_order_and_opaque_bytes() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("query-history.json");
        let equal = br#"{"id":"equal","connectionId":"scope","database":"main","sql":"SELECT 1","executedAt":"1970-01-01T00:00:02Z","executionTimeMs":8,"success":true,"extension":{"amount":18446744073709551617,"raw":[0.12345678901234567890123456789]}}"#;
        let mut seed = b"[".to_vec();
        seed.extend(serde_json::to_vec(&row("old", "SELECT 0", "scope", 1)).unwrap());
        seed.extend(b",");
        seed.extend(equal);
        seed.extend(b"]");
        fs::write(&path, seed).unwrap();
        add(&path, row("peer", "SELECT 2", "other", 3)).unwrap();
        let cutoff = DateTime::from_timestamp(2, 0).unwrap();
        let (removed, kept) = purge(&path, Some(cutoff)).unwrap();
        assert_eq!(removed, 1);
        let ids: Vec<_> = kept.unwrap().into_iter().map(|e| e.id).collect();
        assert_eq!(ids, ["equal", "peer"]);
        let saved = fs::read(&path).unwrap();
        assert!(saved.windows(equal.len()).any(|bytes| bytes == equal));
        let previous = revision(&fs::metadata(&path).unwrap());
        assert_eq!(purge(&path, Some(cutoff)).unwrap().0, 0);
        assert_eq!(revision(&fs::metadata(&path).unwrap()), previous);
        assert_eq!(fs::read(&path).unwrap(), saved);

        let mut repeated = row("unused", " SELECT 1 ", "scope", 4);
        repeated.execution_time_ms = 20;
        add(&path, repeated).unwrap();
        let updated = fs::read_to_string(&path).unwrap();
        assert!(updated.contains(
            r#""extension":{"amount":18446744073709551617,"raw":[0.12345678901234567890123456789]}"#
        ));
        let rows = read(&path).unwrap();
        assert_eq!(rows[0].id, "peer");
        assert_eq!(rows[1].id, "equal");
        assert_eq!(rows[1].sql, "SELECT 1");
        assert_eq!(rows[1].execution_time_ms, 20);
    }

    #[test]
    fn cooperative_writers_merge_and_busy_or_failed_commit_does_not_publish() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("query-history.json");
        let first = FileQueryHistory::open(&path).unwrap();
        let peer = FileQueryHistory::open(&path).unwrap();
        futures_executor::block_on(async {
            first
                .add(row("first", "SELECT 1", "scope", 1))
                .await
                .unwrap();
            peer.add(row("peer", "SELECT 2", "scope", 2)).await.unwrap();
            let accepted = fs::read(&path).unwrap();
            let dir = directory(&path).unwrap().unwrap();
            let held = lock(&dir, named(&path).unwrap()).unwrap();
            let HistoryError { message } = first.delete("first").await.unwrap_err();
            assert_eq!(message, BUSY);
            assert_eq!(
                first.recent(10, None, None, None).await.unwrap()[0].id,
                "first"
            );
            assert_eq!(fs::read(&path).unwrap(), accepted);
            drop(held);
            assert!(transaction_with(
                &path,
                |rows| {
                    rows.clear();
                    Ok(((), true))
                },
                || Err(err(IO))
            )
            .is_err());
            assert_eq!(fs::read(&path).unwrap(), accepted);
            assert!(!fs::read_dir(root.path()).unwrap().any(|entry| {
                entry
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".query-history-stage-")
            }));

            assert_eq!(first.delete("first").await.unwrap(), 1);
            assert_eq!(
                first.recent(10, None, None, None).await.unwrap()[0].id,
                "peer"
            );
            let restarted = FileQueryHistory::open(&path).unwrap();
            assert_eq!(
                restarted.recent(10, None, None, None).await.unwrap()[0].id,
                "peer"
            );
            let malformed = b"invalid JSON";
            fs::write(&path, malformed).unwrap();
            assert!(first.add(row("bad", "SELECT 3", "scope", 3)).await.is_err());
            assert_eq!(fs::read(&path).unwrap(), malformed);
            assert_eq!(
                first.recent(10, None, None, None).await.unwrap()[0].id,
                "peer"
            );
        });
    }
}
