//! The host's query history (N9): one JSON file per store under the data
//! directory, written atomically, with the retention the repository contract
//! assigns to the storage side (the newest `KEEP` entries survive an add).

use async_trait::async_trait;
use datazen::history::{
    HistoryError, HistoryOrder, HistoryScope, MigrationRunFilter, MigrationRunPage,
    MigrationRunRecord, MigrationRunRepository, QueryHistoryEntry, QueryHistoryFilter,
    QueryHistoryPage, QueryHistoryRepository,
};
use datazen_ui_api::native_transfer::MigrationOperation;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// How many query entries the store keeps. The desktop keeps a bounded log;
/// a single JSON document keeps the same discipline.
const KEEP: usize = 1000;

fn io_error(error: impl std::fmt::Display) -> HistoryError {
    HistoryError::new(error.to_string())
}

/// Read query history off the frame loop using the shared history use case.
pub(crate) async fn read_native_query_history(
    history: &datazen::history::HistoryService,
    connection_id: &str,
    current_database: Option<String>,
) -> Result<datazen_ui_api::QueryHistorySnapshot, String> {
    let page = history
        .query_history_page(&QueryHistoryFilter {
            limit: 50,
            connection_id: Some(connection_id),
            ..Default::default()
        })
        .await
        .map_err(|_| "Could not read query history.".to_owned())?;
    Ok(datazen_ui_api::QueryHistorySnapshot {
        current_database: current_database.and_then(history_database_name),
        total: page.total,
        entries: page
            .entries
            .into_iter()
            .map(|entry| datazen_ui_api::ToolbarQueryHistoryEntry {
                record: datazen_ui_api::QueryHistoryRecord {
                    id: entry.id,
                    database: history_database_name(entry.database),
                    executed_at: entry.executed_at.to_rfc3339(),
                    sql: entry.sql,
                    success: entry.success,
                    error_message: entry.error_message,
                },
                execution_time_ms: entry.execution_time_ms,
                rows_affected: entry.rows_affected,
            })
            .collect(),
    })
}

/// Read the persisted history only; this never uses or starts a SQL session.
pub(crate) async fn read_global_query_history(
    history: &datazen::history::HistoryService,
    request: datazen_ui_api::GlobalQueryHistoryRequest,
) -> Result<datazen_ui_api::GlobalQueryHistoryPage, String> {
    use datazen_ui_api::{
        GlobalQueryHistoryEntry, GlobalQueryHistoryOrder, GlobalQueryHistoryPage,
        QueryHistoryRecord,
    };

    let since = request.range_days.map(|days| {
        (chrono::Utc::now() - chrono::Duration::days(i64::from(days.min(90)))).to_rfc3339()
    });
    let order = match request.order {
        GlobalQueryHistoryOrder::Recent => HistoryOrder::Recent,
        GlobalQueryHistoryOrder::Oldest => HistoryOrder::Oldest,
        GlobalQueryHistoryOrder::Slowest => HistoryOrder::Slowest,
    };
    let search = request.search.trim();
    let page = history
        .query_history_page(&QueryHistoryFilter {
            connection_id: request.connection_id.as_deref(),
            database: request.database.as_deref(),
            schema: request.schema.as_deref(),
            search: (!search.is_empty()).then_some(search),
            since: since.as_deref(),
            order,
            ..Default::default()
        })
        .await
        .map_err(|_| "Could not read query history.".to_owned())?;
    Ok(GlobalQueryHistoryPage {
        total: page.total,
        entries: page
            .entries
            .into_iter()
            .map(|entry| GlobalQueryHistoryEntry {
                connection_id: entry.connection_id,
                schema: entry.schema,
                execution_time_ms: entry.execution_time_ms,
                rows_affected: entry.rows_affected,
                record: QueryHistoryRecord {
                    id: entry.id,
                    database: history_database_name(entry.database),
                    // Match chrono serde (the Tauri payload): UTC is Z, not +00:00.
                    executed_at: entry
                        .executed_at
                        .to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true),
                    sql: entry.sql,
                    success: entry.success,
                    error_message: entry.error_message,
                },
            })
            .collect(),
    })
}

pub(crate) mod toolbar_search;

fn history_database_name(database: String) -> Option<String> {
    history_database_label(&database).map(str::to_owned)
}

fn history_database_label(database: &str) -> Option<&str> {
    // SQLite normally resolves to "main". Never show a path from a legacy
    // file-backed fixture or imported history as a database group label.
    let name = database.trim();
    if name.is_empty() || Path::new(name).is_absolute() || name.contains('\\') {
        None
    } else {
        Some(name)
    }
}

fn parse_error(path: &Path, error: impl std::fmt::Display) -> HistoryError {
    HistoryError::new(format!("parse {}: {error}", path.display()))
}

/// The query history store: a JSON array of entries, newest last on disk.
pub struct FileQueryHistory {
    path: PathBuf,
    state: Mutex<Vec<QueryHistoryEntry>>,
    #[cfg(unix)]
    startup: QueryHistoryStartup,
}

#[cfg(unix)]
enum QueryHistoryStartup {
    Available,
    Unavailable,
}

#[cfg(target_os = "linux")]
pub(crate) mod combined_retention_worker;
#[cfg(unix)]
mod query_history_disk;
#[cfg(unix)]
pub(crate) mod query_retention_worker;
#[cfg(unix)]
pub(crate) fn query_retention_error(
    error: HistoryError,
) -> datazen_ui_api::native_query_retention::Error {
    query_history_disk::retention_error(error)
}
#[cfg(unix)]
pub(crate) use query_history_disk::toolbar_clear_review::{
    ToolbarHistoryClearCommitError, ToolbarHistoryClearReview, ToolbarHistoryClearScope,
};
#[cfg(unix)]
pub(crate) use query_history_disk::QueryRetentionReview;

impl FileQueryHistory {
    #[cfg(unix)]
    pub fn open(path: &Path) -> Result<Self, String> {
        let entries = query_history_disk::read(path).map_err(|err| err.to_string())?;
        Ok(Self {
            path: path.to_owned(),
            state: Mutex::new(entries),
            startup: QueryHistoryStartup::Available,
        })
    }

    #[cfg(unix)]
    pub(crate) fn open_for_native_startup(path: &Path) -> Self {
        Self::open(path).unwrap_or_else(|_| {
            // Do not leak a profile path or query contents. This process never
            // retries or writes this history; successful reopen needs a restart.
            tracing::warn!(
                "Query history could not be opened; history is unavailable for this run"
            );
            Self {
                path: path.to_owned(),
                state: Mutex::new(Vec::new()),
                startup: QueryHistoryStartup::Unavailable,
            }
        })
    }

    #[cfg(not(unix))]
    pub(crate) fn open_for_native_startup(path: &Path) -> Self {
        Self::open(path).expect("the query history store opens")
    }

    #[cfg(unix)]
    fn require_started(&self) -> Result<(), HistoryError> {
        match self.startup {
            QueryHistoryStartup::Available => Ok(()),
            QueryHistoryStartup::Unavailable => Err(HistoryError::new(
                "Query history is unavailable for this run.",
            )),
        }
    }

    #[cfg(unix)]
    pub(crate) fn preview_query_retention(
        &self,
        cutoff: Option<chrono::DateTime<chrono::Utc>>,
    ) -> Result<QueryRetentionReview, HistoryError> {
        self.require_started()?;
        query_history_disk::preview_retention(&self.path, cutoff)
    }

    #[cfg(unix)]
    pub(crate) fn commit_query_retention(
        &self,
        review: QueryRetentionReview,
    ) -> Result<u64, HistoryError> {
        self.require_started()?;
        let mut cache = self
            .state
            .lock()
            .map_err(|_| HistoryError::new("Query history is unavailable."))?;
        let (removed, committed) = query_history_disk::commit_retention(&self.path, review)?;
        if let Some(committed) = committed {
            *cache = committed;
        }
        Ok(removed)
    }

    #[cfg(not(unix))]
    pub fn open(path: &Path) -> Result<Self, String> {
        let entries = match std::fs::read_to_string(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(format!("read {}: {error}", path.display())),
            Ok(text) if text.trim().is_empty() => Vec::new(),
            Ok(text) => serde_json::from_str(&text)
                .map_err(|error| format!("parse {}: {error}", path.display()))?,
        };
        Ok(Self {
            path: path.to_owned(),
            state: Mutex::new(entries),
        })
    }

    #[cfg(not(unix))]
    fn persist(&self, entries: &[QueryHistoryEntry]) -> Result<(), HistoryError> {
        let text = serde_json::to_string_pretty(entries)
            .map_err(|error| HistoryError::new(format!("serialize the history: {error}")))?;
        let temp = self.path.with_extension("json.tmp");
        std::fs::write(&temp, text).map_err(io_error)?;
        std::fs::rename(&temp, &self.path).map_err(io_error)?;
        Ok(())
    }
}

#[async_trait]
impl QueryHistoryRepository for FileQueryHistory {
    #[cfg(unix)]
    async fn add(&self, entry: QueryHistoryEntry) -> Result<(), HistoryError> {
        self.require_started()?;
        let mut cache = self
            .state
            .lock()
            .map_err(|_| HistoryError::new("Query history is unavailable."))?;
        let (result, committed) = query_history_disk::add(&self.path, entry)?;
        if let Some(committed) = committed {
            *cache = committed;
        }
        Ok(result)
    }

    #[cfg(not(unix))]
    async fn add(&self, mut entry: QueryHistoryEntry) -> Result<(), HistoryError> {
        let mut entries = self
            .state
            .lock()
            .map_err(|_| HistoryError::new("Query history is unavailable."))?;
        // Match the desktop history contract: repeat the latest statement for
        // this connection/database/schema without accumulating duplicate rows.
        // Keep the existing identity but move the updated outcome to the end.
        if let Some(index) = entries.iter().rposition(|previous| {
            previous.connection_id == entry.connection_id
                && previous.database == entry.database
                && previous.schema == entry.schema
        }) {
            if entries[index].sql.trim() == entry.sql.trim() {
                let previous = entries.remove(index);
                entry.id = previous.id;
                entry.sql = previous.sql;
            }
        }
        // Retention is the storage side's job (the repository contract):
        // the newest KEEP entries survive.
        entries.push(entry);
        let overflow = entries.len().saturating_sub(KEEP);
        if overflow > 0 {
            entries.drain(..overflow);
        }
        self.persist(&entries)?;
        Ok(())
    }

    async fn recent(
        &self,
        limit: usize,
        connection_id: Option<&str>,
        database: Option<&str>,
        schema: Option<&str>,
    ) -> Result<Vec<QueryHistoryEntry>, HistoryError> {
        #[cfg(unix)]
        self.require_started()?;
        let entries = self.state.lock().expect("the history lock");
        let mut matched: Vec<QueryHistoryEntry> = entries
            .iter()
            .rev()
            .filter(|entry| {
                connection_id
                    .map(|id| entry.connection_id == id)
                    .unwrap_or(true)
                    && database.map(|db| entry.database == db).unwrap_or(true)
                    && schema
                        .map(|schema| entry.schema.as_deref() == Some(schema))
                        .unwrap_or(true)
            })
            .take(limit)
            .cloned()
            .collect();
        matched.reverse(); // newest last, matching the desktop's reading order
        Ok(matched)
    }

    async fn page(
        &self,
        filter: &QueryHistoryFilter<'_>,
    ) -> Result<QueryHistoryPage, HistoryError> {
        #[cfg(unix)]
        self.require_started()?;
        let entries = self.state.lock().expect("the history lock");
        let since = filter
            .since
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok());
        let until = filter
            .until
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok());
        let mut matched: Vec<&QueryHistoryEntry> = entries
            .iter()
            .filter(|entry| {
                filter
                    .connection_id
                    .map(|id| entry.connection_id == id)
                    .unwrap_or(true)
                    && filter
                        .database
                        .map(|db| entry.database == db)
                        .unwrap_or(true)
                    && filter
                        .schema
                        .map(|schema| entry.schema.as_deref() == Some(schema))
                        .unwrap_or(true)
                    && filter
                        .search
                        .map(|needle| entry.sql.contains(needle))
                        .unwrap_or(true)
                    && since.as_ref().is_none_or(|cut| entry.executed_at >= *cut)
                    && until.as_ref().is_none_or(|cut| entry.executed_at <= *cut)
            })
            .collect();
        let total = matched.len() as u64;
        // A persisted JSON vector is in append order, not necessarily clock
        // order (for example after imports or a clock adjustment). Match the
        // desktop history page's ORDER BY before truncating the results.
        let chrono_order = |a: &QueryHistoryEntry, b: &QueryHistoryEntry| {
            a.executed_at
                .cmp(&b.executed_at)
                .then_with(|| a.id.cmp(&b.id))
        };
        match filter.order {
            HistoryOrder::Recent => matched.sort_by(|a, b| chrono_order(b, a)),
            HistoryOrder::Oldest => matched.sort_by(|a, b| chrono_order(a, b)),
            HistoryOrder::Slowest => matched.sort_by(|a, b| {
                b.execution_time_ms
                    .cmp(&a.execution_time_ms)
                    .then_with(|| b.executed_at.cmp(&a.executed_at))
            }),
        }
        let selected = matched.into_iter().take(filter.limit).cloned().collect();
        Ok(QueryHistoryPage {
            entries: selected,
            total,
        })
    }

    #[cfg(unix)]
    async fn delete(&self, id: &str) -> Result<u64, HistoryError> {
        self.require_started()?;
        let mut cache = self
            .state
            .lock()
            .map_err(|_| HistoryError::new("Query history is unavailable."))?;
        let (removed, committed) = query_history_disk::delete(&self.path, id)?;
        if let Some(committed) = committed {
            *cache = committed;
        }
        Ok(removed)
    }

    #[cfg(unix)]
    async fn clear_scope(
        &self,
        connection_id: Option<&str>,
        database: Option<&str>,
    ) -> Result<u64, HistoryError> {
        if database.is_some() && connection_id.is_none() {
            return Err(HistoryError::new(
                "A connection is required when clearing one database's query history.",
            ));
        }
        self.require_started()?;
        let mut cache = self
            .state
            .lock()
            .map_err(|_| HistoryError::new("Query history is unavailable."))?;
        let (removed, committed) =
            query_history_disk::clear_scope(&self.path, connection_id, database)?;
        if let Some(committed) = committed {
            *cache = committed;
        }
        Ok(removed)
    }

    #[cfg(unix)]
    async fn purge(
        &self,
        scope: HistoryScope,
        retain_days: Option<u32>,
    ) -> Result<u64, HistoryError> {
        if !matches!(scope, HistoryScope::Query | HistoryScope::All) {
            return Ok(0);
        }
        let cutoff = retain_days
            .map(|days| {
                chrono::Utc::now()
                    .checked_sub_signed(chrono::Duration::days(i64::from(days)))
                    .ok_or_else(|| HistoryError::new("Invalid query history cutoff."))
            })
            .transpose()?;
        self.require_started()?;
        let mut cache = self
            .state
            .lock()
            .map_err(|_| HistoryError::new("Query history is unavailable."))?;
        let (removed, committed) = query_history_disk::purge(&self.path, cutoff)?;
        if let Some(committed) = committed {
            *cache = committed;
        }
        Ok(removed)
    }

    #[cfg(not(unix))]
    async fn clear_scope(
        &self,
        connection_id: Option<&str>,
        database: Option<&str>,
    ) -> Result<u64, HistoryError> {
        if database.is_some() && connection_id.is_none() {
            return Err(HistoryError::new(
                "A connection is required when clearing one database's query history.",
            ));
        }
        let mut entries = self
            .state
            .lock()
            .map_err(|_| HistoryError::new("Query history is unavailable."))?;
        let before = entries.len();
        entries.retain(|entry| {
            connection_id.is_none_or(|connection| entry.connection_id != connection)
                || database.is_none_or(|name| entry.database != name)
        });
        let removed = (before - entries.len()) as u64;
        if removed > 0 {
            self.persist(&entries)?;
        }
        Ok(removed)
    }

    #[cfg(not(unix))]
    async fn delete(&self, id: &str) -> Result<u64, HistoryError> {
        let mut entries = self.state.lock().expect("the history lock");
        let before = entries.len();
        entries.retain(|entry| entry.id != id);
        let removed = (before - entries.len()) as u64;
        if removed > 0 {
            self.persist(&entries)?;
        }
        Ok(removed)
    }

    #[cfg(not(unix))]
    async fn purge(
        &self,
        scope: HistoryScope,
        retain_days: Option<u32>,
    ) -> Result<u64, HistoryError> {
        if !matches!(scope, HistoryScope::Query | HistoryScope::All) {
            return Ok(0); // the workflow domain is not this store's
        }
        let mut entries = self.state.lock().expect("the history lock");
        let before = entries.len();
        match retain_days {
            None => entries.clear(),
            Some(days) => {
                let cutoff = chrono::Utc::now() - chrono::Duration::days(days as i64);
                entries.retain(|entry| entry.executed_at > cutoff);
            }
        }
        let removed = (before - entries.len()) as u64;
        if removed > 0 {
            self.persist(&entries)?;
        }
        Ok(removed)
    }
}

pub(crate) mod migration_run_support;

/// The migration-run store reads complete committed snapshots from disk.
/// Only writers create a sidecar; the lock is on a stable inode, not the
/// JSON inode replaced at commit. A failed replacement never publishes a row.
pub struct FileMigrationRuns {
    path: PathBuf,
}

pub(crate) const UNCONFIRMED_TRANSFER_TARGET: &str = "A previous transfer to this database has an unconfirmed outcome. Check the target before trying again.";

pub(crate) fn unresolved_transfer_matches(
    run: &MigrationRunRecord,
    digest: &str,
    connection_id: Option<&str>,
) -> bool {
    run.operation == MigrationOperation::DataTransfer.as_str()
        && matches!(run.outcome.as_str(), "unknown" | "pending")
        && match run.recovery_target_digest.as_deref() {
            Some(previous) => previous == digest,
            None => connection_id.is_some_and(|id| run.target_connection_id.as_deref() == Some(id)),
        }
}

pub(crate) fn transfer_recovery_parent(run: &MigrationRunRecord) -> Option<&str> {
    run.transfer_recovery_scope.as_ref()?.recovery_of.as_deref()
}

fn transfer_admission_blocked(
    runs: &[MigrationRunRecord],
    run: &MigrationRunRecord,
    digest: &str,
) -> bool {
    if let Some(previous) = runs.iter().find(|previous| previous.id == run.id) {
        return !appends_transfer_receipt(previous, run);
    }
    let parent = transfer_recovery_parent(run);
    if let Some(parent) = parent {
        if !runs.iter().any(|previous| {
            let from_previous_process = previous
                .transfer_recovery_scope
                .as_ref()
                .and_then(|scope| scope.writer_epoch.as_deref())
                .zip(
                    run.transfer_recovery_scope
                        .as_ref()
                        .and_then(|scope| scope.writer_epoch.as_deref()),
                )
                .is_some_and(|(before, after)| before != after);
            previous.id == parent
                && (previous.outcome == "unknown"
                    || (previous.outcome == "pending" && from_previous_process))
                && previous.recovery_target_digest.as_deref() == Some(digest)
        }) || runs.iter().any(|previous| {
            transfer_recovery_parent(previous) == Some(parent)
                && !matches!(previous.outcome.as_str(), "rolled_back" | "not_started")
        }) {
            return true;
        }
    }
    runs.iter().any(|previous| {
        Some(previous.id.as_str()) != parent
            && unresolved_transfer_matches(previous, digest, run.target_connection_id.as_deref())
            && !runs.iter().any(|retry| {
                retry.outcome == "success" && transfer_recovery_parent(retry) == Some(&previous.id)
            })
    })
}

fn appends_transfer_receipt(previous: &MigrationRunRecord, next: &MigrationRunRecord) -> bool {
    if previous.outcome != "pending" {
        return false;
    }
    let (Some(before), Some(after)) = (
        &previous.transfer_recovery_scope,
        &next.transfer_recovery_scope,
    ) else {
        return false;
    };
    let Some((ordinal, receipt)) = after.receipts.last() else {
        return false;
    };
    if after.receipts.len() != before.receipts.len() + 1
        || !after.receipts.starts_with(&before.receipts)
        || receipt.as_ref().is_some_and(String::is_empty)
        || (receipt.is_none() && !before.journals_all_commits)
        || before.receipts.iter().any(|(id, _)| id == ordinal)
        || !before.unknown_tables.iter().any(|(id, _)| id == ordinal)
    {
        return false;
    }
    let mut expected = previous.clone();
    if let Some(scope) = expected.transfer_recovery_scope.as_mut() {
        scope.receipts.push((*ordinal, receipt.clone()));
    }
    expected == *next
}

impl FileMigrationRuns {
    /// Resolve availability on each read or write so a damaged history file
    /// can be reported by the history dialog instead of aborting the host.
    pub(crate) fn new(path: &Path) -> Self {
        Self {
            path: path.to_owned(),
        }
    }

    #[cfg(test)]
    pub fn open(path: &Path) -> Result<Self, String> {
        let store = Self::new(path);
        // Preserve eager validation of an existing document.
        store.read().map_err(|error| error.to_string())?;
        Ok(store)
    }

    fn read(&self) -> Result<Vec<MigrationRunRecord>, HistoryError> {
        match std::fs::read_to_string(&self.path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(error) => Err(HistoryError::new(format!(
                "read migration runs: {}",
                error.kind()
            ))),
            Ok(text) if text.trim().is_empty() => Ok(Vec::new()),
            Ok(text) => serde_json::from_str(&text).map_err(|error| {
                HistoryError::new(format!(
                    "parse migration runs at line {}, column {}",
                    error.line(),
                    error.column(),
                ))
            }),
        }
    }

    fn replace_snapshot(
        &self,
        run: &MigrationRunRecord,
        replace: impl FnOnce(tempfile::NamedTempFile, &Path) -> std::io::Result<()>,
    ) -> Result<(), HistoryError> {
        let parent = self
            .path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.path.with_added_extension("lock"))
            .map_err(io_error)?;
        lock.lock().map_err(io_error)?;
        let mut next = self.read()?;
        // Publish admission in the same locked snapshot that checks recovery.
        // Another process cannot pass the check before the pending row exists.
        if run.operation == MigrationOperation::DataTransfer.as_str()
            && run.outcome == "pending"
            && run
                .recovery_target_digest
                .as_deref()
                .is_some_and(|digest| transfer_admission_blocked(&next, run, digest))
        {
            return Err(HistoryError::new(UNCONFIRMED_TRANSFER_TARGET));
        }
        match next.iter_mut().find(|existing| existing.id == run.id) {
            Some(existing) => *existing = run.clone(),
            None => next.push(run.clone()),
        }
        let mut staged = tempfile::NamedTempFile::new_in(parent).map_err(io_error)?;
        serde_json::to_writer_pretty(staged.as_file_mut(), &next)
            .map_err(|_| HistoryError::new("Could not serialize the migration history."))?;
        staged.as_file().sync_all().map_err(io_error)?;
        replace(staged, &self.path).map_err(io_error)?;
        #[cfg(unix)]
        std::fs::File::open(parent)
            .and_then(|directory| directory.sync_all())
            .map_err(io_error)?;
        Ok(())
    }
}

#[async_trait]
impl MigrationRunRepository for FileMigrationRuns {
    async fn save(&self, run: &MigrationRunRecord) -> Result<(), HistoryError> {
        self.replace_snapshot(run, |staged, target| {
            staged
                .persist(target)
                .map(|_| ())
                .map_err(|error| error.error)
        })
    }

    async fn get(&self, id: &str) -> Result<Option<MigrationRunRecord>, HistoryError> {
        Ok(self.read()?.into_iter().find(|run| run.id == id))
    }

    async fn list(
        &self,
        filter: &MigrationRunFilter,
        offset: u64,
        limit: u64,
    ) -> Result<MigrationRunPage, HistoryError> {
        let mut matched: Vec<_> = self
            .read()?
            .into_iter()
            .filter(|run| {
                filter
                    .operation
                    .as_deref()
                    .is_none_or(|op| run.operation == op)
                    && filter
                        .status
                        .as_deref()
                        .is_none_or(|status| run.status == status)
                    && filter
                        .profile_id
                        .as_deref()
                        .is_none_or(|id| run.profile_id.as_deref() == Some(id))
                    && filter.connection_id.as_deref().is_none_or(|id| {
                        run.source_connection_id.as_deref() == Some(id)
                            || run.target_connection_id.as_deref() == Some(id)
                    })
            })
            .collect();
        // Match the desktop's newest-first list without assuming RFC3339
        // offsets are all spelled alike. An invalid legacy date sorts last.
        matched.sort_by_cached_key(|run| {
            std::cmp::Reverse((
                chrono::DateTime::parse_from_rfc3339(&run.started_at).ok(),
                run.id.clone(),
            ))
        });
        let total = matched.len() as u64;
        let items = matched
            .into_iter()
            .skip(usize::try_from(offset).unwrap_or(usize::MAX))
            .take(usize::try_from(limit).unwrap_or(usize::MAX))
            .collect();
        Ok(MigrationRunPage {
            items,
            total,
            offset,
            limit,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("datazen-rune-history-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("query-history.json")
    }

    fn entry(id: &str, sql: &str, connection: &str) -> QueryHistoryEntry {
        QueryHistoryEntry {
            id: id.into(),
            connection_id: connection.into(),
            database: "main".into(),
            schema: None,
            sql: sql.into(),
            executed_at: chrono::Utc::now(),
            execution_time_ms: 12,
            rows_affected: Some(1),
            success: true,
            error_message: None,
        }
    }

    #[cfg(unix)]
    #[test]
    fn rejected_startup_history_never_reads_as_empty_or_writes_until_restart() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("query-history.json");
        // A valid empty legacy document with JSON whitespace beyond the cap.
        let oversized = [b"[]".as_slice(), &vec![b' '; 32 * 1024 * 1024]].concat();
        for original in [oversized.as_slice(), b"[{broken".as_slice()] {
            std::fs::write(&path, original).unwrap();
            let history = FileQueryHistory::open_for_native_startup(&path);
            futures_executor::block_on(async {
                assert!(history.recent(10, None, None, None).await.is_err());
                assert!(history.page(&QueryHistoryFilter::default()).await.is_err());
                assert!(history
                    .add(entry("lost", "SELECT 1", "live"))
                    .await
                    .is_err());
                assert!(history.delete("lost").await.is_err());
                assert!(history.purge(HistoryScope::Query, None).await.is_err());
                assert_eq!(std::fs::read(&path).unwrap(), original);
                assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);

                // A separately repaired fixture cannot silently enable stale
                // process state. Only a fresh startup may open and use it.
                std::fs::write(&path, b"[]").unwrap();
                assert!(history
                    .add(entry("still-lost", "SELECT 2", "live"))
                    .await
                    .is_err());
                assert_eq!(std::fs::read(&path).unwrap(), b"[]");
                let reopened = FileQueryHistory::open_for_native_startup(&path);
                assert!(reopened
                    .page(&QueryHistoryFilter::default())
                    .await
                    .unwrap()
                    .entries
                    .is_empty());
            });
        }
    }

    #[test]
    fn add_then_recent_reads_the_same_entry_back() {
        let path = temp_path("round-trip");
        let history = FileQueryHistory::open(&path).unwrap();
        futures_executor::block_on(async {
            history.add(entry("q1", "SELECT 1", "live")).await.unwrap();
        });

        // Through a fresh store over the same file: persistence, and the
        // narrow read answers the same entry.
        let history = FileQueryHistory::open(&path).unwrap();
        let recent =
            futures_executor::block_on(history.recent(10, Some("live"), Some("main"), None))
                .unwrap();
        assert_eq!(recent.len(), 1);
        assert_eq!(recent[0].id, "q1");
        assert_eq!(recent[0].sql, "SELECT 1");

        // The filter is a filter: another connection sees nothing.
        let other =
            futures_executor::block_on(history.recent(10, Some("other"), None, None)).unwrap();
        assert!(other.is_empty(), "the connection filter narrows");
    }

    #[test]
    fn retention_keeps_the_newest_entries() {
        let path = temp_path("retention");
        let history = FileQueryHistory::open(&path).unwrap();
        for index in 0..(KEEP + 10) {
            let mut tail = entry("", &format!("SELECT {index}"), "live");
            tail.id = format!("q{index:05}");
            futures_executor::block_on(history.add(tail)).unwrap();
        }
        let runs = std::fs::read_to_string(&path).unwrap();
        let entries: Vec<QueryHistoryEntry> = serde_json::from_str(&runs).unwrap();
        assert_eq!(entries.len(), KEEP, "the store keeps exactly KEEP entries");
        assert_eq!(
            entries.first().unwrap().id,
            "q00010",
            "the oldest beyond KEEP dropped"
        );
        assert_eq!(
            entries.last().unwrap().id,
            format!("q{:05}", KEEP + 9),
            "the newest kept"
        );
    }

    #[test]
    fn migration_runs_save_get_and_list() {
        let dir =
            std::env::temp_dir().join(format!("datazen-rune-history-runs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // A record in the sync domain's full wire shape — the store only
        // moves it, so the test builds it through serde.
        let run: MigrationRunRecord = serde_json::from_value(serde_json::json!({
            "id": "run-1", "operation": "data_sync", "status": "succeeded",
            "outcome": "applied", "phase": "done", "profileId": null,
            "profileRevision": null, "sourceConnectionId": "src", "targetConnectionId": "dst",
            "startedAt": "2026-01-01T00:00:00Z", "finishedAt": null,
            "selectedCount": 1, "committedCount": 1, "failedCount": 0,
            "conflictCount": 0, "cancelled": false, "rollbackOutcome": "none",
            "errorSummary": null
        }))
        .expect("the record deserializes from the wire shape");
        let store = FileMigrationRuns::open(&dir.join("runs.json")).unwrap();
        futures_executor::block_on(async {
            store.save(&run).await.unwrap();
        });
        let got = futures_executor::block_on(store.get("run-1"))
            .unwrap()
            .expect("the run is there");
        assert_eq!(got.operation, "data_sync");
        let listed =
            futures_executor::block_on(store.list(&MigrationRunFilter::default(), 0, 10)).unwrap();
        assert_eq!(listed.total, 1);
        // The connection filter narrows by either side of the run.
        let by_connection = futures_executor::block_on(store.list(
            &MigrationRunFilter {
                connection_id: Some("dst".into()),
                ..MigrationRunFilter::default()
            },
            0,
            10,
        ))
        .unwrap();
        assert_eq!(by_connection.total, 1, "the target side matches");
        let by_other = futures_executor::block_on(store.list(
            &MigrationRunFilter {
                connection_id: Some("other".into()),
                ..MigrationRunFilter::default()
            },
            0,
            10,
        ))
        .unwrap();
        assert_eq!(by_other.total, 0, "an unrelated connection matches nothing");
    }

    fn synthetic_migration_run(id: &str) -> MigrationRunRecord {
        let at = chrono::DateTime::parse_from_rfc3339("2026-11-29T12:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        crate::history::migration_run_support::transfer_terminal_record(
            crate::history::migration_run_support::AcceptedTransferRun {
                id: id.into(),
                source_connection_id: "owned-src".into(),
                target_connection_id: "owned-dst".into(),
                started_at: at,
                finished_at: at + chrono::Duration::seconds(1),
            },
            crate::history::migration_run_support::TerminalTransfer::WorkerError {
                write_started: false,
            },
        )
    }

    #[test]
    fn migration_history_failed_replace_keeps_both_disk_and_reader_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("migration-runs.json");
        let store = FileMigrationRuns::open(&path).unwrap();
        let saved = synthetic_migration_run("saved");
        let uncommitted = synthetic_migration_run("must-not-appear");
        futures_executor::block_on(store.save(&saved)).unwrap();
        let before = std::fs::read(&path).unwrap();

        let err = store.replace_snapshot(&uncommitted, |staged, target| {
            assert_eq!(target, path.as_path());
            let proposed: Vec<MigrationRunRecord> =
                serde_json::from_reader(std::fs::File::open(staged.path()).unwrap()).unwrap();
            assert!(proposed.contains(&uncommitted));
            Err(std::io::ErrorKind::PermissionDenied.into())
        });
        assert!(err.is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        futures_executor::block_on(async {
            assert!(store.get(&uncommitted.id).await.unwrap().is_none());
            let reopened = FileMigrationRuns::open(&path).unwrap();
            assert_eq!(reopened.get(&saved.id).await.unwrap(), Some(saved));
        });
    }

    #[test]
    fn database_transfer_admission_is_atomic_across_independent_openers() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("migration-runs.json");
        let ready = std::sync::Barrier::new(2);
        let pending = |id: &str, connection: &str, digest: &str| {
            let mut run = synthetic_migration_run(id);
            run.status = "running".into();
            run.outcome = "pending".into();
            run.recovery_target_digest = Some(digest.into());
            run.target_connection_id = Some(connection.into());
            run.transfer_recovery_scope =
                Some(datazen::history::migration_run::TransferRecoveryScope {
                    database: "app".into(),
                    schema: None,
                    unknown_tables: vec![(1, "records".into())],
                    insert_plan: None,
                    recovery_of: None,
                    receipts: Vec::new(),
                    not_started: Vec::new(),
                    journals_all_commits: false,
                    writer_epoch: None,
                });
            run
        };
        let first = pending("first", "connection-a", "same-target");
        let second = pending("second", "connection-b", "same-target");
        let save = |run: &MigrationRunRecord| {
            let store = FileMigrationRuns::open(&path).unwrap();
            ready.wait();
            futures_executor::block_on(store.save(run))
        };
        let results = std::thread::scope(|scope| {
            let child = scope.spawn(|| save(&first));
            let second_result = save(&second);
            (child.join().unwrap(), second_result)
        });
        let (winner, loser, error) = match results {
            (Ok(()), Err(error)) => (first, second, error),
            (Err(error), Ok(())) => (second, first, error),
            other => panic!("expected one admission: {other:?}"),
        };
        assert_eq!(error.message, UNCONFIRMED_TRANSFER_TARGET);
        let reopened = FileMigrationRuns::open(&path).unwrap();
        futures_executor::block_on(async {
            assert!(reopened.get(&loser.id).await.unwrap().is_none());
            let independent = pending("independent", "connection-a", "other-target");
            reopened.save(&independent).await.unwrap();
            let mut settled = winner;
            settled
                .transfer_recovery_scope
                .as_mut()
                .unwrap()
                .receipts
                .push((1, Some("receipt".into())));
            reopened.save(&settled).await.unwrap();
            assert!(
                reopened.save(&settled).await.is_err(),
                "a pending update must append evidence"
            );
            settled.outcome = "success".into();
            settled.status = "completed".into();
            reopened.save(&settled).await.unwrap();
            let mut unresolved = loser;
            unresolved
                .transfer_recovery_scope
                .as_mut()
                .unwrap()
                .writer_epoch = Some("original".into());
            reopened.save(&unresolved).await.unwrap();

            let mut retry = pending("retry", "connection-b", "same-target");
            retry.transfer_recovery_scope.as_mut().unwrap().recovery_of =
                Some(unresolved.id.clone());
            assert!(reopened.save(&retry).await.is_err());
            retry.transfer_recovery_scope.as_mut().unwrap().writer_epoch = Some("original".into());
            assert!(reopened.save(&retry).await.is_err());
            retry.transfer_recovery_scope.as_mut().unwrap().writer_epoch =
                Some("replacement".into());
            let mut competing = retry.clone();
            competing.id = "duplicate-retry".into();
            reopened.save(&retry).await.unwrap();
            let second_opener = FileMigrationRuns::open(&path).unwrap();
            assert!(second_opener.save(&competing).await.is_err());
            retry
                .transfer_recovery_scope
                .as_mut()
                .unwrap()
                .receipts
                .push((1, Some("retry-receipt".into())));
            reopened.save(&retry).await.unwrap();
            retry.outcome = "success".into();
            reopened.save(&retry).await.unwrap();
            assert!(second_opener.save(&competing).await.is_err());
            assert_eq!(
                second_opener.get(&unresolved.id).await.unwrap(),
                Some(unresolved)
            );
            second_opener
                .save(&pending("fresh", "connection-b", "same-target"))
                .await
                .unwrap();
        });
    }

    #[test]
    fn migration_history_independent_openers_do_not_drop_rows_or_duplicate_an_id() {
        use std::sync::{Arc, Barrier};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("migration-runs.json");
        let first = FileMigrationRuns::open(&path).unwrap();
        let second = FileMigrationRuns::open(&path).unwrap();
        assert!(!path.exists());
        assert!(
            !path.with_added_extension("lock").exists(),
            "read-only open creates nothing"
        );
        let start = Arc::new(Barrier::new(2));
        let child_start = start.clone();
        std::thread::scope(|scope| {
            let one = scope.spawn(move || {
                child_start.wait();
                futures_executor::block_on(first.save(&synthetic_migration_run("first"))).unwrap();
            });
            let two = scope.spawn(move || {
                start.wait();
                futures_executor::block_on(second.save(&synthetic_migration_run("second")))
                    .unwrap();
            });
            one.join().unwrap();
            two.join().unwrap();
        });
        let reopened = FileMigrationRuns::open(&path).unwrap();
        let mut update = synthetic_migration_run("first");
        update.error_summary = None;
        futures_executor::block_on(async {
            reopened.save(&update).await.unwrap();
            assert_eq!(reopened.get("first").await.unwrap(), Some(update));
            assert!(reopened.get("second").await.unwrap().is_some());
            assert_eq!(
                reopened
                    .list(&MigrationRunFilter::default(), 0, 25)
                    .await
                    .unwrap()
                    .total,
                2
            );
        });
    }

    #[test]
    fn migration_history_bad_existing_json_is_an_error_not_an_empty_store() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("migration-runs.json");
        let store = FileMigrationRuns::open(&path).unwrap();
        let corrupt = b"[{broken";
        std::fs::write(&path, corrupt).unwrap();
        assert!(FileMigrationRuns::open(&path).is_err());
        futures_executor::block_on(async {
            assert!(store
                .list(&MigrationRunFilter::default(), 0, 25)
                .await
                .is_err());
            assert!(store
                .save(&synthetic_migration_run("refused"))
                .await
                .is_err());
        });
        assert_eq!(std::fs::read(&path).unwrap(), corrupt);
    }
}

/// Count retained Native historical rows by stored owner, not by resolving a
/// live connection. Never return the archived SQL, errors, or row contents.
#[cfg(target_os = "linux")]
pub(crate) fn collect_connection_impact(
    data_dir: &Path,
    connection_id: &str,
    impact: &mut datazen::connection::impact::ConnectionImpact,
) {
    use datazen::connection::impact::{ReferenceCoverage, ReferenceKind, ReferencePoint};
    use std::{io::Read, os::unix::fs::OpenOptionsExt};

    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct QueryOwner {
        connection_id: String,
    }

    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct MigrationOwner {
        source_connection_id: Option<String>,
        target_connection_id: Option<String>,
    }

    fn bounded_rows<T: serde::de::DeserializeOwned>(path: &Path) -> Option<Vec<T>> {
        const MAX_BYTES: u64 = 16 * 1024 * 1024;
        let file = match std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)
        {
            Ok(file) => file,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Some(Vec::new()),
            Err(_) => return None,
        };
        if !file.metadata().ok()?.is_file() {
            return None;
        }
        let mut bytes = Vec::new();
        file.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() as u64 > MAX_BYTES {
            return None;
        }
        serde_json::from_slice(&bytes).ok()
    }

    let query = bounded_rows::<QueryOwner>(&data_dir.join("query-history.json")).map(|rows| {
        rows.into_iter()
            .filter(|r| r.connection_id == connection_id)
            .count()
    });
    let migrations =
        bounded_rows::<MigrationOwner>(&data_dir.join("migration-runs.json")).map(|rows| {
            rows.into_iter()
                .filter(|r| {
                    r.source_connection_id.as_deref() == Some(connection_id)
                        || r.target_connection_id.as_deref() == Some(connection_id)
                })
                .count()
        });
    if !connection_id.is_empty() {
        for (id, label, count) in [
            ("queryHistory", "Query history", query),
            ("migrationHistory", "Migration history", migrations),
        ] {
            if let Some(count) = count.filter(|count| *count > 0) {
                impact.references.push(ReferencePoint {
                    kind: ReferenceKind::History,
                    id: id.into(),
                    parent_id: None,
                    label: format!("{label} ({count})"),
                    role: "historicalOwner".into(),
                });
            }
        }
    }
    impact.coverage.insert(
        ReferenceKind::History,
        if query.is_some() && migrations.is_some() && !connection_id.is_empty() {
            ReferenceCoverage::Inspected
        } else {
            ReferenceCoverage::Unavailable
        },
    );
    impact.sort_and_dedup();
}
