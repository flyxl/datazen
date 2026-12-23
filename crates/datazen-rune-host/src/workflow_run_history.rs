//! Bounded local history for completed native workflow runs.

use datazen_ui_api::{WorkflowExecutionResult, WorkflowRunListItem, WorkflowRunRecord};
#[cfg(not(target_os = "linux"))]
use std::fs::File;
#[cfg(not(target_os = "linux"))]
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[cfg(target_os = "linux")]
mod disk;
#[cfg(target_os = "linux")]
pub(crate) use disk::{retention_error, WorkflowRetentionReview};

const KEEP_RUNS: usize = 100;
const MAX_BYTES: u64 = 16 * 1024 * 1024;

pub(crate) struct FileWorkflowRunHistory {
    path: PathBuf,
    rows: Mutex<Result<Vec<WorkflowRunRecord>, String>>,
}

impl FileWorkflowRunHistory {
    pub(crate) fn open(path: &Path) -> Self {
        Self {
            path: path.to_owned(),
            rows: Mutex::new(Self::read(path)),
        }
    }

    #[cfg(target_os = "linux")]
    fn read(path: &Path) -> Result<Vec<WorkflowRunRecord>, String> {
        disk::read(path)
    }

    #[cfg(not(target_os = "linux"))]
    fn read(path: &Path) -> Result<Vec<WorkflowRunRecord>, String> {
        let file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.to_string()),
        };
        let mut bytes = Vec::new();
        file.take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| error.to_string())?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err("Workflow history exceeds its storage limit.".into());
        }
        serde_json::from_slice(&bytes)
            .map_err(|_| "Could not read the local workflow history.".to_owned())
    }

    #[cfg(not(target_os = "linux"))]
    fn persist(&self, bytes: &[u8]) -> Result<(), String> {
        let parent = self
            .path
            .parent()
            .ok_or("Workflow history has no parent directory.")?;
        let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
        tmp.write_all(bytes).map_err(|error| error.to_string())?;
        tmp.as_file()
            .sync_all()
            .map_err(|error| error.to_string())?;
        tmp.persist(&self.path).map_err(|error| error.to_string())?;
        Ok(())
    }

    pub(crate) fn record(
        &self,
        workflow_id: String,
        workflow_name: String,
        result: WorkflowExecutionResult,
    ) -> Result<String, String> {
        let now = chrono::Local::now();
        let new = WorkflowRunRecord {
            id: datazen::workflow::history::new_run_id(now),
            workflow_id,
            workflow_name,
            // Do not persist the operator's raw parameter map. The report
            // is the existing engine output and is only opened on demand.
            variables: Default::default(),
            result,
            created_at: now.to_rfc3339(),
        };
        #[cfg(target_os = "linux")]
        {
            let mut guard = self
                .rows
                .lock()
                .map_err(|_| "Workflow history is unavailable.")?;
            let current = guard.as_mut().map_err(|error| error.clone())?;
            let (id, latest) = disk::record(&self.path, new)?;
            *current = latest;
            Ok(id)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let mut guard = self.rows.lock().map_err(|error| error.to_string())?;
            let current = guard.as_mut().map_err(|error| error.clone())?;
            let newest = serde_json::to_vec(&new).map_err(|error| error.to_string())?;
            let mut total = newest.len() as u64 + 2;
            if total > MAX_BYTES {
                return Err("Workflow report exceeds its history storage limit.".into());
            }
            let mut encoded = vec![newest];
            for entry in current.iter().rev().take(KEEP_RUNS - 1) {
                let older = serde_json::to_vec(entry).map_err(|error| error.to_string())?;
                let size = older.len() as u64 + 1;
                if total + size > MAX_BYTES {
                    break;
                }
                total += size;
                encoded.push(older);
            }
            // Preserve oldest-first storage; replay and clear observe the new data
            // only after the entire bounded document has been persisted.
            let mut bytes = Vec::with_capacity(total as usize);
            bytes.push(b'[');
            for (i, row) in encoded.iter().rev().enumerate() {
                if i > 0 {
                    bytes.push(b',');
                }
                bytes.extend_from_slice(row);
            }
            bytes.push(b']');
            self.persist(&bytes)?;
            let retain = encoded.len() - 1;
            let remove = current.len().saturating_sub(retain);
            current.drain(..remove);
            let run_id = new.id.clone();
            current.push(new);
            Ok(run_id)
        }
    }

    pub(crate) fn list(&self) -> Result<Vec<WorkflowRunListItem>, String> {
        let guard = self.rows.lock().map_err(|error| error.to_string())?;
        let rows = guard.as_ref().map_err(Clone::clone)?;
        Ok(rows
            .iter()
            .rev()
            .map(|row| WorkflowRunListItem {
                id: row.id.clone(),
                workflow_id: row.workflow_id.clone(),
                workflow_name: row.workflow_name.clone(),
                success: row.result.success,
                total_time_ms: row.result.total_time_ms,
                created_at: row.created_at.clone(),
            })
            .collect())
    }

    pub(crate) fn get(&self, id: &str) -> Result<Option<WorkflowRunRecord>, String> {
        let guard = self.rows.lock().map_err(|error| error.to_string())?;
        let rows = guard.as_ref().map_err(Clone::clone)?;
        Ok(rows.iter().find(|row| row.id == id).cloned())
    }

    /// Inspect exactly one historical row by ID for a Dashboard capture.
    /// An ambiguous/corrupt ID cannot silently select the first row.
    pub(crate) fn inspect_dashboard_capture<R>(
        &self,
        id: &str,
        inspect: impl FnOnce(&WorkflowRunRecord) -> R,
    ) -> Result<Option<R>, String> {
        let guard = self.rows.lock().map_err(|error| error.to_string())?;
        let rows = guard.as_ref().map_err(Clone::clone)?;
        let mut matches = rows.iter().filter(|row| row.id == id);
        let first = matches.next();
        if matches.next().is_some() {
            return Err("The original workflow run ID is ambiguous.".into());
        }
        Ok(first.map(inspect))
    }

    /// Remove only entries strictly older than a finite confirmed cutoff.
    pub(crate) fn retain_before(&self, cutoff: &str) -> Result<usize, String> {
        let cutoff = chrono::DateTime::parse_from_rfc3339(cutoff)
            .map_err(|_| "Invalid workflow history cutoff.".to_owned())?;
        if cutoff.with_timezone(&chrono::Utc) > chrono::Utc::now() - chrono::Duration::days(1) {
            return Err("Workflow retention must keep at least one day.".into());
        }
        #[cfg(target_os = "linux")]
        {
            self.retain_latest(Some(cutoff.with_timezone(&chrono::Utc)))
        }
        #[cfg(not(target_os = "linux"))]
        {
            let mut guard = self.rows.lock().map_err(|error| error.to_string())?;
            let rows = guard.as_mut().map_err(|error| error.clone())?;
            let mut retained = Vec::with_capacity(rows.len());
            for row in rows.iter() {
                let instant = chrono::DateTime::parse_from_rfc3339(&row.created_at)
                    .map_err(|_| "Invalid timestamp in local workflow history.".to_owned())?;
                if instant >= cutoff {
                    retained.push(row);
                }
            }
            let removed = rows.len() - retained.len();
            if removed != 0 {
                let bytes = serde_json::to_vec(&retained).map_err(|error| error.to_string())?;
                if bytes.len() as u64 > MAX_BYTES {
                    return Err("Workflow history exceeds its storage limit.".into());
                }
                self.persist(&bytes)?;
                *rows = retained.into_iter().cloned().collect();
            }
            Ok(removed)
        }
    }

    pub(crate) fn clear(&self) -> Result<(), String> {
        #[cfg(target_os = "linux")]
        {
            self.retain_latest(None).map(|_| ())
        }
        #[cfg(not(target_os = "linux"))]
        {
            let mut guard = self.rows.lock().map_err(|error| error.to_string())?;
            let rows = guard.as_mut().map_err(|error| error.clone())?;
            self.persist(b"[]")?;
            rows.clear();
            Ok(())
        }
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn preview_retention(
        &self,
        cutoff: Option<chrono::DateTime<chrono::Utc>>,
    ) -> Result<WorkflowRetentionReview, String> {
        if cutoff.is_some_and(|time| time > chrono::Utc::now() - chrono::Duration::days(1)) {
            return Err("Workflow retention must keep at least one day.".into());
        }
        // Open-time Unavailable remains explicit; do not promote a recovered
        // external file into this instance. Do not hold the cache lock for I/O.
        self.rows
            .lock()
            .map_err(|_| "Workflow history is unavailable.")?
            .as_ref()
            .map_err(Clone::clone)?;
        disk::preview(&self.path, cutoff)
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn commit_retention(
        &self,
        review: WorkflowRetentionReview,
    ) -> Result<usize, String> {
        let mut guard = self
            .rows
            .lock()
            .map_err(|_| "Workflow history is unavailable.")?;
        let current = guard.as_mut().map_err(|error| error.clone())?;
        let (removed, latest) = disk::commit(&self.path, review)?;
        if let Some(latest) = latest {
            *current = latest;
        }
        Ok(removed)
    }

    #[cfg(target_os = "linux")]
    fn retain_latest(
        &self,
        cutoff: Option<chrono::DateTime<chrono::Utc>>,
    ) -> Result<usize, String> {
        let mut guard = self
            .rows
            .lock()
            .map_err(|_| "Workflow history is unavailable.")?;
        let current = guard.as_mut().map_err(|error| error.clone())?;
        let (removed, latest) = disk::retain(&self.path, cutoff)?;
        *current = latest;
        Ok(removed)
    }
}

#[cfg(test)]
mod retention_tests {
    use super::*;

    fn seed(path: &Path, times: &[&str]) -> Vec<u8> {
        let rows: Vec<_> = times
            .iter()
            .enumerate()
            .map(|(i, time)| {
                serde_json::json!({
                    "id": format!("fixture-{i}"),
                    "workflowId": "retention-fixture",
                    "workflowName": "Disposable retention fixture",
                    "variables": {},
                    "result": { "success": true, "finalOutput": "", "steps": [], "totalTimeMs": 1 },
                    "createdAt": time,
                })
            })
            .collect();
        let bytes = serde_json::to_vec_pretty(&rows).unwrap();
        std::fs::write(path, &bytes).unwrap();
        bytes
    }

    const CUTOFF: &str = "2020-04-01T00:00:00Z";
    const TIMES: &[&str] = &[
        "2020-04-01T07:59:59+08:00",
        "2020-04-01T08:00:00+08:00",
        "2020-04-01T08:00:01+08:00",
    ];

    #[test]
    fn one_day_finite_retention_is_allowed_but_less_than_one_day_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workflow-run-history.json");
        let original = seed(&path, TIMES);
        let store = FileWorkflowRunHistory::open(&path);
        let now = chrono::Utc::now();
        let one_day = now - chrono::Duration::days(1);
        let too_recent = now - chrono::Duration::hours(23);
        assert!(store.retain_before(&too_recent.to_rfc3339()).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), original);
        assert_eq!(
            store.retain_before(&one_day.to_rfc3339()).unwrap(),
            TIMES.len()
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn one_day_preview_is_read_only_and_less_than_one_day_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workflow-run-history.json");
        let original = seed(&path, TIMES);
        let store = FileWorkflowRunHistory::open(&path);
        let now = chrono::Utc::now();
        assert!(store
            .preview_retention(Some(now - chrono::Duration::hours(23)))
            .is_err());
        let reviewed = store
            .preview_retention(Some(now - chrono::Duration::days(1)))
            .unwrap();
        assert_eq!(reviewed.count(), TIMES.len());
        assert_eq!(std::fs::read(&path).unwrap(), original);
    }

    #[test]
    fn finite_retention_keeps_the_exact_boundary_and_newer_runs_after_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workflow-run-history.json");
        seed(&path, TIMES);
        let store = FileWorkflowRunHistory::open(&path);
        assert_eq!(store.retain_before(CUTOFF).unwrap(), 1);
        for read in [store, FileWorkflowRunHistory::open(&path)] {
            let ids: Vec<_> = read.list().unwrap().into_iter().map(|row| row.id).collect();
            assert_eq!(ids, ["fixture-2", "fixture-1"]);
        }
    }

    #[test]
    fn finite_retention_does_not_publish_failed_or_invalid_work() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workflow-run-history.json");
        let corrupt = seed(&path, &[TIMES[0], "bad timestamp"]);
        let store = FileWorkflowRunHistory::open(&path);
        assert!(store.retain_before(CUTOFF).is_err());
        assert!(store.retain_before("2100-01-01T00:00:00Z").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), corrupt);

        let original = seed(&path, TIMES);
        let store = FileWorkflowRunHistory::open(&path);
        let old = dir.path().join("unchanged-history.json");
        std::fs::rename(&path, &old).unwrap();
        // A directory at the publication path makes persist fail independent
        // of process permissions. Both the old disk bytes and cache survive.
        std::fs::create_dir(&path).unwrap();
        assert!(store.retain_before(CUTOFF).is_err());
        assert_eq!(std::fs::read(&old).unwrap(), original);
        assert_eq!(store.list().unwrap().len(), 3);
        std::fs::remove_dir(&path).unwrap();
        std::fs::rename(&old, &path).unwrap();
        assert_eq!(store.retain_before(CUTOFF).unwrap(), 1);
    }
}
