//! Linux workflow run history. Cooperating writers share a stable sidecar;
//! only exact committed postimages may replace the caller’s local cache.
use super::{WorkflowRunRecord, KEEP_RUNS, MAX_BYTES};
use crate::history_disk::{HistoryFile, Revision};
use chrono::{DateTime, Utc};
use rustix::fs::{openat, Mode, OFlags};
use std::fs::TryLockError;
use std::{fs::File, os::unix::fs::MetadataExt, path::Path};
const LIMIT: usize = MAX_BYTES as usize;
const IO: &str = "Workflow history is unavailable.";
const BUSY: &str = "Workflow history is busy.";
const INVALID: &str = "Workflow history has an invalid document.";
const LARGE: &str = "Workflow history exceeds the 16 MiB limit.";
const STALE: &str = "Workflow history changed before commit.";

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

const DISK: HistoryFile<String> = HistoryFile {
    limit: LIMIT,
    allow_blank: false,
    stage_prefix: ".workflow-history-stage-",
    io: || err(IO),
    invalid: || err(INVALID),
    large: || err(LARGE),
    stale: || err(STALE),
};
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
    let m = DISK.metadata(&lock)?;
    if !m.is_file()
        || m.nlink() != 1
        || m.mode() & 0o077 != 0
        || m.uid() != DISK.metadata(dir)?.uid()
    {
        return Err(err(IO));
    }
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Err(err(BUSY)),
        Err(_) => return Err(err(IO)),
    }
    let current = DISK.child(dir, &sidecar)?.ok_or_else(|| err(STALE))?;
    let seen = DISK.metadata(&current)?;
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

fn read_rows(source: &File) -> Result<(Revision, Vec<Row>)> {
    DISK.read_rows(
        source,
        |row: &WorkflowRunRecord| &row.id,
        |entry, raw| {
            let created = DateTime::parse_from_rfc3339(&entry.created_at)
                .map_err(|_| err(INVALID))?
                .with_timezone(&Utc);
            Ok(Row {
                entry,
                raw,
                created,
            })
        },
    )
}

pub(super) fn read(path: &Path) -> Result<Vec<WorkflowRunRecord>> {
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

fn anchored_transaction<T>(
    path: &Path,
    reviewed_parent: Option<&File>,
    change: impl FnOnce(&mut Vec<Row>) -> Result<(T, bool)>,
    before_commit: impl FnOnce() -> Result<()>,
) -> Result<Latest<T>> {
    let dir = DISK.directory(path)?.ok_or_else(|| err(IO))?;
    let name = DISK.named(path)?;
    if let Some(reviewed) = reviewed_parent {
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
    let (value, changed) = change(&mut rows)?;
    DISK.exact(&dir, name, before)?;
    if !changed {
        // The retained cache may predate a cooperating writer. Adopt the
        // validated current postimage without replacing the history file.
        DISK.current_parent(path, &dir)?;
        return Ok((value, rows.into_iter().map(|row| row.entry).collect()));
    }
    DISK.replace(
        path,
        &dir,
        before,
        rows.iter().map(|row| row.raw.as_slice()),
        before_commit,
    )?;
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
        let identity = DISK.metadata(&self.parent)?;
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
    let parent = DISK.directory(path)?.ok_or_else(|| err(IO))?;
    let name = DISK.named(path)?;
    DISK.current_parent(path, &parent)?;
    let (revision, rows) = match DISK.child(&parent, name)? {
        Some(file) => {
            let (revision, rows) = read_rows(&file)?;
            (Some(revision), rows)
        }
        None => (None, Vec::new()),
    };
    let (digest, count) = digest_candidates(&rows, cutoff);
    DISK.exact(&parent, name, revision)?;
    DISK.current_parent(path, &parent)?;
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
mod tests;
