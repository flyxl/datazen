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
        let before = crate::history_disk::revision(&fs::metadata(&path).unwrap());
        drop(reviewed);
        assert_eq!(fs::read_to_string(&path).unwrap(), initial);
        assert_eq!(
            crate::history_disk::revision(&fs::metadata(&path).unwrap()),
            before
        );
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
        let dir = DISK.directory(&path).unwrap().unwrap();
        let sidecar = lock(&dir, DISK.named(&path).unwrap()).unwrap();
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
        let empty = crate::history_disk::revision(&fs::metadata(&path).unwrap());
        peer.clear().unwrap();
        assert_eq!(
            crate::history_disk::revision(&fs::metadata(&path).unwrap()),
            empty
        );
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
        let committed = crate::history_disk::revision(&fs::metadata(&path).unwrap());
        let bytes = fs::read(&path).unwrap();
        assert_eq!(local.list().unwrap().len(), 1);
        assert!(local.get("old").unwrap().is_some());
        local.clear().unwrap();
        assert!(local.list().unwrap().is_empty());
        assert!(local.get("old").unwrap().is_none());
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert_eq!(
            crate::history_disk::revision(&fs::metadata(&path).unwrap()),
            committed
        );
    }

    #[test]
    fn oversized_workflow_history_opens_unavailable_and_refuses_all_writes() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("workflow-run-history.json");
        let file = fs::File::create(&path).unwrap();
        file.set_len(MAX_BYTES + 1).unwrap();
        let before = crate::history_disk::revision(&file.metadata().unwrap());
        let store = FileWorkflowRunHistory::open(&path);
        assert_eq!(store.list().unwrap_err(), LARGE);
        assert_eq!(store.clear().unwrap_err(), LARGE);
        assert_eq!(
            crate::history_disk::revision(&file.metadata().unwrap()),
            before
        );
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }

    #[test]
    fn workflow_history_rejects_blank_input_invalid_dates_and_duplicate_ids() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("workflow-run-history.json");
        let entry = fixture_row("duplicate", "2020-04-01T00:00:00Z");
        for contents in [
            String::from(" \r\n\t"),
            format!("[{}]", fixture_row("invalid", "not-a-date")),
            format!("[{entry},{entry}]"),
        ] {
            fs::write(&path, &contents).unwrap();
            assert_eq!(read(&path).unwrap_err(), INVALID);
            assert_eq!(fs::read_to_string(&path).unwrap(), contents);
        }
    }
}
