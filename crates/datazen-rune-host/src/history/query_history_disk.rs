//! Unix query-history transactions. Cooperating writers share a stable sidecar;
//! only exact committed postimages may replace the caller’s local cache.
use super::{HistoryError, QueryHistoryEntry, KEEP};
use crate::history_disk::{HistoryFile, Revision};
use chrono::{DateTime, Utc};
use std::{fs::File, os::unix::fs::MetadataExt, path::Path};
#[cfg(unix)]
pub(crate) mod toolbar_clear_review;
mod writer;
use writer::lock;

const LIMIT: usize = 32 * 1024 * 1024;
const IO: &str = "Query history is unavailable.";
const BUSY: &str = "Query history is busy.";
const INVALID: &str = "Query history has an invalid document.";
const LARGE: &str = "Query history exceeds the 32 MiB limit.";
const STALE: &str = "Query history changed before commit.";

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

const DISK: HistoryFile<HistoryError> = HistoryFile {
    limit: LIMIT,
    allow_blank: true,
    stage_prefix: ".query-history-stage-",
    io: || err(IO),
    invalid: || err(INVALID),
    large: || err(LARGE),
    stale: || err(STALE),
};

struct Row {
    entry: QueryHistoryEntry,
    raw: Vec<u8>,
}

fn read_rows(source: &File) -> Result<(Revision, Vec<Row>)> {
    DISK.read_rows(
        source,
        |row: &QueryHistoryEntry| &row.id,
        |entry, raw| Ok(Row { entry, raw }),
    )
}

pub(super) fn read(path: &Path) -> Result<Vec<QueryHistoryEntry>> {
    let Some(dir) = DISK.directory(path)? else {
        return Ok(Vec::new());
    };
    match DISK.child(&dir, DISK.named(path)?)? {
        None => Ok(Vec::new()),
        Some(file) => Ok(read_rows(&file)?
            .1
            .into_iter()
            .map(|row| row.entry)
            .collect()),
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
    let dir = DISK.directory(path)?.ok_or_else(|| err(IO))?;
    let name = DISK.named(path)?;
    if let Some(reviewed) = reviewed_parent {
        // Reject an already replaced profile before creating a sidecar. Any
        // concurrent exchange after this still cannot redirect the anchored
        // open into the replacement directory; recheck before proceeding.
        DISK.same_parent(reviewed, &dir)?;
        DISK.current_parent(path, &dir)?;
    }
    let _lock = lock(&dir, name)?;
    if reviewed_parent.is_some() {
        DISK.current_parent(path, &dir)?;
    }
    let (before, mut rows) = match DISK.child(&dir, name)?.as_ref() {
        Some(file) => {
            let (before, found) = read_rows(file)?;
            (Some(before), found)
        }
        None => (None, Vec::new()),
    };
    let (value, changed) = change(&dir, before, &mut rows)?;
    DISK.exact(&dir, name, before)?;
    if !changed {
        return Ok((value, None));
    }
    DISK.replace(
        path,
        &dir,
        before,
        rows.iter().map(|row| row.raw.as_slice()),
        before_commit,
    )?;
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
    let mut scan = DISK.scan(old);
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
    let close = scan.offset() - 1;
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
        let identity = DISK.metadata(&self.parent)?;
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
    let parent = DISK.directory(path)?.ok_or_else(|| err(IO))?;
    let name = DISK.named(path)?;
    DISK.current_parent(path, &parent)?;
    let (before, rows) = match DISK.child(&parent, name)? {
        Some(file) => {
            let (before, rows) = read_rows(&file)?;
            (Some(before), rows)
        }
        None => (None, Vec::new()),
    };
    let (digest, count) = candidate_digest(&rows, cutoff);
    DISK.exact(&parent, name, before)?;
    DISK.current_parent(path, &parent)?;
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
            DISK.same_parent(&review.parent, dir)?;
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
mod tests;
