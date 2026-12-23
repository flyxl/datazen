//! Private, append-only Workflow table terminal results. Never used to publish
//! an active widget result without an independently revalidated current key.
use super::workflow_widget_lifetime::Lifetime;
use rustix::fs::{openat, renameat_with, Dir, Mode, OFlags, RenameFlags};
use std::{
    fs::File,
    io::{Read, Write},
    os::unix::fs::MetadataExt,
};
use uuid::Uuid;

const MAX_V2_BYTES: u64 = 16 * 1024;
const MAX_BYTES: u64 = 48 * 1024;
// JSON escaping can expand a 64 KiB UTF-8 payload sixfold. Keep v2/v3
// envelopes independently bounded by their original limits.
const MAX_V4_BYTES: u64 = 512 * 1024;
const MAX_PROFILE_ENTRIES: usize = 4096;
const MAX_SCOPE_RECORDS: usize = 512;
const MAX_VISIBLE_RUNS: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Key {
    widget_birth: [u8; 32],
    workflow_revision: [u8; 32],
    connection_store_revision: [u8; 32],
    sqlite_main_identity_digest: [u8; 32],
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Terminal {
    version: u8,
    execution: Uuid,
    completed_at_ms: u64,
    key: Key,
    integer_rows: Vec<i64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    series: Vec<TerminalSeries>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scalar: Option<ScalarPayload>,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct TerminalSeries {
    column: String,
    values: Vec<Option<i64>>,
}

#[derive(Debug, PartialEq, Eq)]
enum Error {
    Unavailable,
    Invalid,
    AlreadyRecorded,
    WrongScope,
    DurabilityUnknown,
}

impl Key {
    fn prefix(&self) -> String {
        use sha2::{Digest, Sha256};
        use std::fmt::Write as _;
        let mut digest = Sha256::new();
        digest.update(b"datazen-workflow-widget-retained-history-v2");
        digest.update(self.widget_birth);
        digest.update(self.workflow_revision);
        digest.update(self.connection_store_revision);
        digest.update(self.sqlite_main_identity_digest);
        let mut name = String::from("workflow-widget-run-v2-");
        for byte in digest.finalize() {
            let _ = write!(&mut name, "{byte:02x}");
        }
        name.push('-');
        name
    }

    fn from_observations(
        widget: &Lifetime,
        source_revision: [u8; 32],
        connection_store_revision: [u8; 32],
        sqlite_main_identity: &str,
    ) -> Self {
        use sha2::{Digest, Sha256};
        let mut digest = Sha256::new();
        digest.update(b"datazen-workflow-projection-main-file-id-v1");
        digest.update(sqlite_main_identity.as_bytes());
        Self {
            widget_birth: widget.digest(),
            workflow_revision: source_revision,
            connection_store_revision,
            sqlite_main_identity_digest: digest.finalize().into(),
        }
    }
}

// Not an IPC/API type. Call only after a valid typed driver result from the
// exact host-issued request, never when rendering a creation capture.
impl Terminal {
    #[cfg(test)]
    fn from_driver_success(
        execution: Uuid,
        key: Key,
        rows: Vec<Option<i64>>,
    ) -> Result<Self, Error> {
        if rows.len() > 256 {
            return Err(Error::Invalid);
        }
        let integer_rows = rows
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .ok_or(Error::Invalid)?;
        Self::from_projection(execution, key, integer_rows, Vec::new())
    }

    fn from_projection(
        execution: Uuid,
        key: Key,
        integer_rows: Vec<i64>,
        series: Vec<TerminalSeries>,
    ) -> Result<Self, Error> {
        if execution.get_version_num() != 4 {
            return Err(Error::Invalid);
        }
        let version = if series.is_empty() { 2 } else { 3 };
        let completed_at_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .and_then(|age| u64::try_from(age.as_millis()).ok())
            .ok_or(Error::Unavailable)?;
        let terminal = Self {
            version,
            execution,
            completed_at_ms,
            key,
            integer_rows,
            series,
            scalar: None,
        };
        terminal
            .valid_shape()
            .then_some(terminal)
            .ok_or(Error::Invalid)
    }

    fn matches_series(&self, columns: &[String]) -> bool {
        self.version != 4
            && self
                .series
                .iter()
                .map(|series| series.column.as_str())
                .eq(columns.iter().map(String::as_str))
    }

    fn valid_shape(&self) -> bool {
        self.integer_rows.len() <= 256
            && match self.version {
                2 => self.series.is_empty() && self.scalar.is_none(),
                3 => {
                    self.scalar.is_none()
                        && !self.series.is_empty()
                        && self.series.len() <= 7
                        && self.integer_rows.windows(2).all(|pair| pair[0] < pair[1])
                        && self.series.iter().enumerate().all(|(i, s)| {
                            s.values.len() == self.integer_rows.len()
                                && !s.column.is_empty()
                                && s.column.len() <= 255
                                && !self.series[..i]
                                    .iter()
                                    .any(|prev| prev.column.eq_ignore_ascii_case(&s.column))
                        })
                }
                4 => {
                    self.integer_rows.is_empty()
                        && self.series.is_empty()
                        && self.scalar.as_ref().is_some_and(ScalarPayload::valid)
                }
                _ => false,
            }
    }
}

fn envelope_limit(version: u8) -> u64 {
    match version {
        2 => MAX_V2_BYTES,
        3 => MAX_BYTES,
        4 => MAX_V4_BYTES,
        _ => 0,
    }
}

fn event_name(key: &Key, execution: Uuid) -> String {
    format!("{}{execution}.json", key.prefix())
}

#[cfg(test)]
fn publish(root: &File, result: Terminal) -> Result<(), Error> {
    publish_checked(root, result, || true)
}

fn publish_checked(
    root: &File,
    result: Terminal,
    authorized: impl Fn() -> bool,
) -> Result<(), Error> {
    if !authorized() {
        return Err(Error::Unavailable);
    }
    if !result.valid_shape() {
        return Err(Error::Invalid);
    }
    let bytes = serde_json::to_vec(&result).map_err(|_| Error::Invalid)?;
    let stage = format!(".workflow-widget-run-stage-{}", Uuid::new_v4());
    let destination = event_name(&result.key, result.execution);
    let mut file = File::from(
        openat(
            root,
            stage.as_str(),
            OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )
        .map_err(|_| Error::Unavailable)?,
    );
    let operation = (|| {
        if bytes.len() as u64 > envelope_limit(result.version) {
            return Err(Error::Invalid);
        }
        file.write_all(&bytes)
            .and_then(|()| file.sync_all())
            .map_err(|_| Error::Unavailable)?;
        if !authorized() {
            return Err(Error::Unavailable);
        }
        renameat_with(
            root,
            stage.as_str(),
            root,
            destination.as_str(),
            RenameFlags::NOREPLACE,
        )
        .map_err(|e| {
            if e == rustix::io::Errno::EXIST {
                Error::AlreadyRecorded
            } else {
                Error::Unavailable
            }
        })?;
        root.sync_all().map_err(|_| Error::DurabilityUnknown)
    })();
    if matches!(
        operation,
        Err(Error::Unavailable | Error::Invalid | Error::AlreadyRecorded)
    ) {
        let _ = rustix::fs::unlinkat(root, stage.as_str(), rustix::fs::AtFlags::empty());
    }
    operation
}

fn read_record(root: &File, execution: Uuid, currently_verified: &Key) -> Result<Terminal, Error> {
    read_bounded(root, execution, currently_verified, false)
}

fn read_bounded(
    root: &File,
    execution: Uuid,
    currently_verified: &Key,
    scalar: bool,
) -> Result<Terminal, Error> {
    let max = if scalar { MAX_V4_BYTES } else { MAX_BYTES };
    let file = File::from(
        openat(
            root,
            event_name(currently_verified, execution).as_str(),
            OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
            Mode::empty(),
        )
        .map_err(|_| Error::Unavailable)?,
    );
    let metadata = file.metadata().map_err(|_| Error::Unavailable)?;
    if !metadata.is_file()
        || metadata.nlink() != 1
        || metadata.mode() & 0o7777 != 0o600
        || metadata.uid() != rustix::process::geteuid().as_raw()
        || metadata.len() > max
    {
        return Err(Error::Invalid);
    }
    let mut bytes = Vec::new();
    file.take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Unavailable)?;
    if bytes.len() as u64 != metadata.len() {
        return Err(Error::Invalid);
    }
    let result: Terminal = serde_json::from_slice(&bytes).map_err(|_| Error::Invalid)?;
    if (result.version == 4) != scalar
        || !result.valid_shape()
        || result.execution != execution
        || metadata.len() > envelope_limit(result.version)
    {
        return Err(Error::Invalid);
    }
    if result.key != *currently_verified {
        return Err(Error::WrongScope);
    }
    Ok(result)
}

#[cfg(test)]
fn read_exact(root: &File, execution: Uuid, currently_verified: &Key) -> Result<Vec<i64>, Error> {
    Ok(read_record(root, execution, currently_verified)?.integer_rows)
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct RunSummary {
    pub(crate) execution: Uuid,
    pub(crate) completed_at_ms: u64,
    pub(crate) row_count: usize,
}

fn list_exact(root: &File, key: &Key, columns: &[String]) -> Result<Vec<RunSummary>, Error> {
    list_matching(root, key, false, |record| {
        record
            .matches_series(columns)
            .then_some(record.integer_rows.len())
    })
}

fn list_matching(
    root: &File,
    key: &Key,
    scalar: bool,
    count: impl Fn(&Terminal) -> Option<usize>,
) -> Result<Vec<RunSummary>, Error> {
    let prefix = key.prefix();
    let mut scoped = Vec::new();
    for (position, entry) in Dir::read_from(root)
        .map_err(|_| Error::Unavailable)?
        .enumerate()
    {
        if position >= MAX_PROFILE_ENTRIES {
            return Err(Error::Unavailable);
        }
        let entry = entry.map_err(|_| Error::Unavailable)?;
        let Ok(name) = entry.file_name().to_str() else {
            continue;
        };
        let Some(id) = name
            .strip_prefix(&prefix)
            .and_then(|name| name.strip_suffix(".json"))
        else {
            continue;
        };
        if scoped.len() >= MAX_SCOPE_RECORDS {
            return Err(Error::Unavailable);
        }
        let execution = Uuid::parse_str(id).map_err(|_| Error::Invalid)?;
        if execution.get_version_num() != 4 || execution.to_string() != id {
            return Err(Error::Invalid);
        }
        let record = read_bounded(root, execution, key, scalar)?;
        let row_count = count(&record).ok_or(Error::WrongScope)?;
        scoped.push(RunSummary {
            execution,
            completed_at_ms: record.completed_at_ms,
            row_count,
        });
    }
    scoped.sort_unstable_by_key(|item| std::cmp::Reverse((item.completed_at_ms, item.execution)));
    scoped.truncate(MAX_VISIBLE_RUNS);
    Ok(scoped)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_integer_result_preserves_nulls_and_refuses_wrong_series_even_in_history() {
        let dir = tempfile::tempdir().unwrap();
        let root = File::open(dir.path()).unwrap();
        let id = Uuid::new_v4();
        let key = Key {
            widget_birth: [1; 32],
            workflow_revision: [3; 32],
            connection_store_revision: [5; 32],
            sqlite_main_identity_digest: [7; 32],
        };
        let series = vec![
            TerminalSeries {
                column: "amount".into(),
                values: vec![None, Some(-3)],
            },
            TerminalSeries {
                column: "fee".into(),
                values: vec![Some(i64::MAX), Some(0)],
            },
        ];
        let good = Terminal::from_projection(id, key.clone(), vec![4, 9], series).unwrap();
        assert_eq!(good.version, 3);
        publish(&root, good).unwrap();
        drop(root);
        let root = File::open(dir.path()).unwrap();
        let record = read_record(&root, id, &key).unwrap();
        assert_eq!(record.integer_rows, vec![4, 9]);
        assert_eq!(record.series[0].values, vec![None, Some(-3)]);
        assert_eq!(record.series[1].values, vec![Some(i64::MAX), Some(0)]);
        assert_eq!(
            list_exact(&root, &key, &["amount".into(), "fee".into()]).unwrap()[0].row_count,
            2
        );
        assert_eq!(
            list_exact(&root, &key, &["fee".into(), "amount".into()]),
            Err(Error::WrongScope)
        );
        assert_eq!(list_exact(&root, &key, &[]), Err(Error::WrongScope));
        assert!(matches!(
            Terminal::from_projection(
                Uuid::new_v4(),
                key,
                vec![4, 9],
                vec![TerminalSeries {
                    column: "amount".into(),
                    values: vec![None]
                }]
            ),
            Err(Error::Invalid)
        ));
    }

    #[test]
    fn restart_never_overwrites_and_refuses_other_revision_or_birth() {
        let dir = tempfile::tempdir().unwrap();
        let root = File::open(dir.path()).unwrap();
        let execution = Uuid::new_v4();
        let original = Key {
            widget_birth: [1; 32],
            workflow_revision: [3; 32],
            connection_store_revision: [5; 32],
            sqlite_main_identity_digest: [7; 32],
        };
        publish(
            &root,
            Terminal::from_driver_success(execution, original.clone(), vec![Some(42)]).unwrap(),
        )
        .unwrap();
        drop(root);
        let root = File::open(dir.path()).unwrap();
        assert_eq!(read_exact(&root, execution, &original), Ok(vec![42]));
        assert_eq!(
            publish(
                &root,
                Terminal::from_driver_success(execution, original.clone(), vec![Some(99)]).unwrap()
            ),
            Err(Error::AlreadyRecorded)
        );
        assert_eq!(read_exact(&root, execution, &original), Ok(vec![42]));
        assert_eq!(
            read_exact(
                &root,
                execution,
                &Key {
                    widget_birth: [2; 32],
                    ..original.clone()
                }
            ),
            Err(Error::Unavailable)
        );
        assert_eq!(
            read_exact(
                &root,
                execution,
                &Key {
                    workflow_revision: [4; 32],
                    ..original.clone()
                }
            ),
            Err(Error::Unavailable)
        );
        assert_eq!(
            read_exact(
                &root,
                execution,
                &Key {
                    connection_store_revision: [6; 32],
                    ..original.clone()
                }
            ),
            Err(Error::Unavailable)
        );
        assert_eq!(
            read_exact(
                &root,
                execution,
                &Key {
                    sqlite_main_identity_digest: [8; 32],
                    ..original.clone()
                }
            ),
            Err(Error::Unavailable)
        );
        let history = list_exact(&root, &original, &[]).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].execution, execution);
        assert_eq!(history[0].row_count, 1);
        let other = Key {
            widget_birth: [2; 32],
            ..original.clone()
        };
        assert!(list_exact(&root, &other, &[]).unwrap().is_empty());
        std::fs::rename(
            dir.path().join(event_name(&original, execution)),
            dir.path().join(event_name(&other, execution)),
        )
        .unwrap();
        assert_eq!(list_exact(&root, &other, &[]), Err(Error::WrongScope));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}

use super::{
    host_scope, workflow_observation::observe_saved_workflow, workflow_projection_recipe,
    FileDashboardStore, FileWorkflowStore, WorkflowDefinitionRepository,
};
use crate::startup_diagnostics_consent::ProfileAnchor;
use datazen::workflow::domain::model::{WorkflowDefinition, WorkflowStep, WorkflowVisibility};
use datazen_driver_api::{ConnectionHandle, DatabaseDriver};
use std::{path::Path, sync::Arc};

/// Opaque to IPC. Only the native adapter can queue it with an exact session owner.
pub(crate) struct RunIntent {
    anchor: ProfileAnchor,
    board: String,
    widget: String,
    workflow: String,
    sqlite_main_identity: String,
    key: Key,
    pub(crate) pending_report: bool,
}

impl RunIntent {
    pub(crate) fn prepare(
        anchor: ProfileAnchor,
        data: &Path,
        dashboards: &FileDashboardStore,
        workflows: &FileWorkflowStore,
        board: &str,
        widget: &str,
        workflow: &str,
        sqlite_main_identity: &str,
    ) -> Option<Self> {
        let (key, recipe) = source(
            &anchor,
            data,
            dashboards,
            workflows,
            board,
            widget,
            workflow,
            sqlite_main_identity,
        )?;
        Some(Self {
            anchor,
            board: board.to_owned(),
            widget: widget.to_owned(),
            workflow: workflow.to_owned(),
            sqlite_main_identity: sqlite_main_identity.to_owned(),
            key,
            pending_report: matches!(recipe, GuardedRecipe::Pending { .. }),
        })
    }

    pub(crate) fn ticket(
        &self,
        generation: u32,
        handle_id: &str,
        pool_id: &str,
    ) -> datazen_ui_api::native_dashboard_workflow_widget::Ticket {
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        hash.update(b"datazen-widget-session-ticket-v1");
        hash.update(self.key.prefix().as_bytes());
        hash.update(generation.to_le_bytes());
        for part in [handle_id, pool_id] {
            hash.update((part.len() as u64).to_le_bytes());
            hash.update(part.as_bytes());
        }
        datazen_ui_api::native_dashboard_workflow_widget::Ticket(hash.finalize().into())
    }

    pub(crate) fn admits_recipe(
        &self,
        data: &Path,
        dashboards: &FileDashboardStore,
        workflows: &FileWorkflowStore,
        connection: &str,
    ) -> Option<()> {
        self.projection_columns(data, dashboards, workflows, connection)
            .map(|_| ())
    }

    fn projection_columns(
        &self,
        data: &Path,
        dashboards: &FileDashboardStore,
        workflows: &FileWorkflowStore,
        connection: &str,
    ) -> Option<(String, Vec<String>)> {
        let (key, definition) = source(
            &self.anchor,
            data,
            dashboards,
            workflows,
            &self.board,
            &self.widget,
            &self.workflow,
            &self.sqlite_main_identity,
        )?;
        if key != self.key {
            return None;
        }
        let projection = definition.project(&self.workflow, connection)?;
        Some((
            projection.column.to_owned(),
            projection
                .additional
                .into_iter()
                .map(str::to_owned)
                .collect(),
        ))
    }

    /// Read only by exact run ID and current widget/recipe, never execute a
    /// recipe or fall back to creation captures or shared Workflow history.
    pub(crate) fn read(
        &self,
        data: &Path,
        dashboards: &FileDashboardStore,
        workflows: &FileWorkflowStore,
        connection: &str,
        execution: Uuid,
        session_still_current: impl Fn() -> bool,
    ) -> Option<datazen_ui_api::native_dashboard_workflow_widget::ProjectionTable> {
        let recheck = || {
            if !session_still_current() {
                return None;
            }
            self.projection_columns(data, dashboards, workflows, connection)
        };
        if execution.get_version_num() != 4 {
            return None;
        }
        let columns = recheck()?;
        let root = self.anchor.try_clone_current_root()?;
        let record = read_record(&root, execution, &self.key).ok()?;
        if recheck()? != columns || !record.matches_series(&columns.1) {
            return None;
        }
        use datazen_ui_api::native_dashboard_workflow_widget::{
            ProjectionNumericSeries, ProjectionTable,
        };
        Some(ProjectionTable {
            column: columns.0,
            rows: record.integer_rows,
            series: record
                .series
                .into_iter()
                .map(|s| ProjectionNumericSeries {
                    column: s.column,
                    values: s.values,
                })
                .collect(),
        })
    }

    pub(crate) fn list(
        &self,
        data: &Path,
        dashboards: &FileDashboardStore,
        workflows: &FileWorkflowStore,
        connection: &str,
        session_still_current: impl Fn() -> bool,
    ) -> Option<Vec<RunSummary>> {
        if !session_still_current() {
            return None;
        }
        let columns = self.projection_columns(data, dashboards, workflows, connection)?;
        let root = self.anchor.try_clone_current_root()?;
        let history = list_exact(&root, &self.key, &columns.1).ok()?;
        let rechecked = self.projection_columns(data, dashboards, workflows, connection)?;
        (rechecked == columns && session_still_current()).then_some(history)
    }

    pub(crate) async fn preflight(
        &self,
        data: &Path,
        dashboards: &FileDashboardStore,
        workflows: &FileWorkflowStore,
        connection: &str,
        driver: &Arc<dyn DatabaseDriver>,
        handle: &ConnectionHandle,
        session_still_current: impl Fn() -> bool,
    ) -> Option<datazen_driver_sqlite::ProjectionMainProof> {
        if !session_still_current() {
            return None;
        }
        let (key, definition) = source(
            &self.anchor,
            data,
            dashboards,
            workflows,
            &self.board,
            &self.widget,
            &self.workflow,
            &self.sqlite_main_identity,
        )?;
        if key != self.key {
            return None;
        }
        let projection = definition.project(&self.workflow, connection)?;
        let proof = datazen_driver_sqlite::preflight_retained_main_integer_projection(
            driver,
            handle,
            projection.table,
            projection.column,
            &projection.additional,
            projection.limit,
            &self.sqlite_main_identity,
        )
        .await
        .ok()?;
        self.admits_recipe(data, dashboards, workflows, connection)?;
        (session_still_current() && proof.still_current()).then_some(proof)
    }

    pub(crate) async fn run(
        &self,
        data: &Path,
        dashboards: &FileDashboardStore,
        workflows: &FileWorkflowStore,
        connection: &str,
        driver: &Arc<dyn DatabaseDriver>,
        handle: &ConnectionHandle,
        proof: &datazen_driver_sqlite::ProjectionMainProof,
        session_still_current: impl Fn() -> bool,
    ) -> Option<Uuid> {
        let recheck = || {
            let (key, definition) = source(
                &self.anchor,
                data,
                dashboards,
                workflows,
                &self.board,
                &self.widget,
                &self.workflow,
                &self.sqlite_main_identity,
            )?;
            (key == self.key && session_still_current() && proof.still_current())
                .then_some(definition)
        };
        let definition = recheck()?;
        let projection = definition.project(&self.workflow, connection)?;
        let rows = datazen_driver_sqlite::read_retained_main_integer_projection(
            driver,
            handle,
            projection.table,
            projection.column,
            &projection.additional,
            projection.limit,
            proof,
        )
        .await
        .ok()?;
        recheck()?;
        let root = self.anchor.try_clone_current_root()?;
        let execution = Uuid::new_v4();
        let mut keys = Vec::with_capacity(rows.len());
        let mut series: Vec<TerminalSeries> = projection
            .additional
            .iter()
            .map(|column| TerminalSeries {
                column: (*column).to_owned(),
                values: Vec::with_capacity(rows.len()),
            })
            .collect();
        for row in rows {
            if row.values.len() != series.len() {
                return None;
            }
            keys.push(row.primary_key);
            for (column, value) in series.iter_mut().zip(row.values) {
                column.values.push(value);
            }
        }
        let terminal = Terminal::from_projection(execution, self.key.clone(), keys, series).ok()?;
        publish_checked(&root, terminal, || recheck().is_some()).ok()?;
        // Even a genuinely archived result cannot become current if the
        // workflow or widget changed between revalidation and publication.
        recheck()?;
        Some(execution)
    }
}

enum GuardedRecipe {
    Workflow(WorkflowDefinition),
    Pending { connection: String, sql: String },
}

impl GuardedRecipe {
    fn project<'a>(
        &'a self,
        id: &str,
        connection: &str,
    ) -> Option<workflow_projection_recipe::Projection<'a>> {
        match self {
            Self::Workflow(definition) => {
                workflow_projection_recipe::parse(select_recipe(definition, id, connection)?)
            }
            Self::Pending {
                connection: owner,
                sql,
            } if owner == connection => workflow_projection_recipe::parse_pending(sql),
            Self::Pending { .. } => None,
        }
    }
}

fn source(
    anchor: &ProfileAnchor,
    data: &Path,
    dashboards: &FileDashboardStore,
    workflows: &FileWorkflowStore,
    board: &str,
    widget: &str,
    workflow: &str,
    sqlite_main_identity: &str,
) -> Option<(Key, GuardedRecipe)> {
    if !anchor.app_root_matches(data) {
        return None;
    }
    let store_revision = anchor.workflow_projection_store_revision()?;
    if let Some((birth, revision, connection, sql)) = dashboards.pending_projection(
        board,
        widget,
        workflow,
        store_revision,
        sqlite_main_identity,
    ) {
        use sha2::{Digest, Sha256};
        let mut digest = Sha256::new();
        digest.update(b"datazen-workflow-projection-main-file-id-v1");
        digest.update(sqlite_main_identity.as_bytes());
        let key = Key {
            widget_birth: birth,
            workflow_revision: revision,
            connection_store_revision: store_revision,
            sqlite_main_identity_digest: digest.finalize().into(),
        };
        return Some((key, GuardedRecipe::Pending { connection, sql }));
    }
    let birth = dashboards.workflow_table_lifetime(board, widget, workflow)?;
    let cached = workflows.get_workflow(&host_scope(), workflow).ok()??;
    let saved = observe_saved_workflow(anchor, data, workflow, &cached).ok()?;
    let definition = decode_projection_workflow(&saved.record.definition_yaml)?;
    Some((
        Key::from_observations(
            &birth,
            saved.content_revision,
            store_revision,
            sqlite_main_identity,
        ),
        GuardedRecipe::Workflow(definition),
    ))
}

pub(crate) fn manual_report_source_revision(
    anchor: &ProfileAnchor,
    data: &Path,
    workflows: &FileWorkflowStore,
    workflow: &str,
    connection: &str,
) -> Option<[u8; 32]> {
    let cached = workflows.get_workflow(&host_scope(), workflow).ok()??;
    let saved = observe_saved_workflow(anchor, data, workflow, &cached).ok()?;
    let definition = decode_projection_workflow(&saved.record.definition_yaml)?;
    workflow_projection_recipe::parse(select_recipe(&definition, workflow, connection)?)?;
    Some(saved.content_revision)
}

fn select_recipe<'a>(d: &'a WorkflowDefinition, id: &str, connection: &str) -> Option<&'a str> {
    if d.id != id
        || d.visibility != WorkflowVisibility::User
        || !matches!(d.version.as_deref(), None | Some("1"))
        || d.schedule.is_some()
        || !d.variables.is_empty()
        || !d.blocks.is_empty()
        || d.output.is_some()
        || d.timeout_secs.is_some()
        || d.error_handling.is_some()
        || d.connection.as_deref() != Some(connection)
        || d.database.as_deref() != Some("main")
    {
        return None;
    }
    let [WorkflowStep::Query {
        sql,
        connection: None,
        database: None,
        timeout_secs: None,
        on_error: None,
        ..
    }] = d.steps.as_slice()
    else {
        return None;
    };
    Some(sql)
}

fn decode_projection_workflow(raw: &str) -> Option<WorkflowDefinition> {
    use serde_yaml::Value;
    let document: Value = serde_yaml::from_str(raw).ok()?;
    let root = document.as_mapping()?;
    let allowed = [
        "id",
        "name",
        "description",
        "version",
        "author",
        "variables",
        "connection",
        "database",
        "steps",
        "blocks",
        "output",
        "timeout_secs",
        "error_handling",
        "schedule",
        "visibility",
    ];
    if root
        .keys()
        .any(|key| !key.as_str().is_some_and(|s| allowed.contains(&s)))
    {
        return None;
    }
    let [step] = root
        .get(Value::String("steps".into()))?
        .as_sequence()?
        .as_slice()
    else {
        return None;
    };
    let allowed_step = [
        "type",
        "id",
        "sql",
        "connection",
        "database",
        "timeout_secs",
        "on_error",
    ];
    if step
        .as_mapping()?
        .keys()
        .any(|k| !k.as_str().is_some_and(|s| allowed_step.contains(&s)))
    {
        return None;
    }
    serde_yaml::from_value(document).ok()
}

// A checked driver identity is deliberately not the legacy SQLite identity.
// Keep the wire key unchanged; the driver domain-separates its digest.
pub(crate) struct IntegerTableHistory(Key);

use datazen_driver_api::retained_report::{IntegerReportProjection, IntegerReportTable};

impl IntegerTableHistory {
    pub(crate) fn from_verified(
        widget_birth: [u8; 32],
        workflow_revision: [u8; 32],
        connection_store_revision: [u8; 32],
        source_digest: [u8; 32],
    ) -> Self {
        Self(Key {
            widget_birth,
            workflow_revision,
            connection_store_revision,
            sqlite_main_identity_digest: source_digest,
        })
    }

    pub(crate) fn publish(
        &self,
        root: &File,
        execution: Uuid,
        plan: &IntegerReportProjection,
        table: &IntegerReportTable,
        current: impl Fn() -> bool,
    ) -> Option<()> {
        let columns = std::iter::once(&plan.primary_key).chain(plan.additional.iter());
        if !current()
            || !(1..=7).contains(&plan.additional.len())
            || !(1..=256).contains(&plan.limit)
            || plan
                .additional
                .iter()
                .any(|c| c.eq_ignore_ascii_case(&plan.primary_key))
            || !columns.eq(table.columns.iter())
            || table.rows.len() > usize::from(plan.limit)
        {
            return None;
        }
        let mut keys = Vec::with_capacity(table.rows.len());
        let mut series: Vec<_> = plan
            .additional
            .iter()
            .map(|column| TerminalSeries {
                column: column.clone(),
                values: Vec::with_capacity(table.rows.len()),
            })
            .collect();
        for row in &table.rows {
            let (key, cells) = row.split_first()?;
            if cells.len() != series.len() {
                return None;
            }
            keys.push((*key)?);
            for (s, cell) in series.iter_mut().zip(cells) {
                s.values.push(*cell);
            }
        }
        let result = Terminal::from_projection(execution, self.0.clone(), keys, series).ok()?;
        publish_checked(root, result, &current).ok()?;
        current().then_some(())
    }

    pub(crate) fn list(
        &self,
        root: &File,
        plan: &IntegerReportProjection,
        current: impl Fn() -> bool,
    ) -> Option<Vec<RunSummary>> {
        if !current() {
            return None;
        }
        let runs = list_exact(root, &self.0, &plan.additional).ok()?;
        current().then_some(runs)
    }

    pub(crate) fn read(
        &self,
        root: &File,
        execution: Uuid,
        plan: &IntegerReportProjection,
        current: impl Fn() -> bool,
    ) -> Option<IntegerReportTable> {
        if !current() || execution.get_version_num() != 4 {
            return None;
        }
        let record = read_record(root, execution, &self.0).ok()?;
        if record.version != 3
            || !record.matches_series(&plan.additional)
            || record.integer_rows.len() > usize::from(plan.limit)
        {
            return None;
        }
        let columns = std::iter::once(plan.primary_key.clone())
            .chain(plan.additional.iter().cloned())
            .collect();
        let rows = record
            .integer_rows
            .into_iter()
            .enumerate()
            .map(|(i, key)| {
                std::iter::once(Some(key))
                    .chain(record.series.iter().map(|s| s.values[i]))
                    .collect()
            })
            .collect();
        current().then_some(IntegerReportTable { columns, rows })
    }
}

#[cfg(test)]
#[test]
fn typed_table_run_reopens_v3_without_executing_or_crossing_sources() {
    let dir = tempfile::tempdir().unwrap();
    let scope =
        |source| IntegerTableHistory::from_verified([1; 32], [2; 32], [3; 32], [source; 32]);
    let plan = IntegerReportProjection {
        table: "sales".into(),
        primary_key: "id".into(),
        additional: vec!["qty".into(), "fee".into()],
        limit: 12,
    };
    let columns = vec!["id".to_string(), "qty".into(), "fee".into()];
    let rows = vec![
        vec![Some(i64::MIN), None, Some(i64::MAX)],
        vec![Some(2), Some(0), None],
    ];
    let root = File::open(dir.path()).unwrap();
    let id = Uuid::new_v4();
    let empty = Uuid::new_v4();
    scope(4)
        .publish(
            &root,
            id,
            &plan,
            &IntegerReportTable {
                columns: columns.clone(),
                rows: rows.clone(),
            },
            || true,
        )
        .unwrap();
    scope(4)
        .publish(
            &root,
            empty,
            &plan,
            &IntegerReportTable {
                columns: columns.clone(),
                rows: vec![],
            },
            || true,
        )
        .unwrap();
    drop(root);
    let root = File::open(dir.path()).unwrap();
    assert_eq!(scope(4).list(&root, &plan, || true).unwrap().len(), 2);
    let loaded = scope(4).read(&root, id, &plan, || true).unwrap();
    assert_eq!((loaded.columns, loaded.rows), (columns.clone(), rows));
    let loaded = scope(4).read(&root, empty, &plan, || true).unwrap();
    assert_eq!((loaded.columns, loaded.rows), (columns, vec![]));
    assert!(scope(5).list(&root, &plan, || true).unwrap().is_empty());
    assert!(scope(5).read(&root, id, &plan, || true).is_none());
    assert!(scope(4).read(&root, id, &plan, || false).is_none());
}

use datazen_driver_api::retained_report::{
    ReportScalar, ScalarReportProjection, ScalarReportTable,
};

#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ScalarPayload {
    columns: Vec<String>,
    rows: Vec<Vec<StoredScalar>>,
}

// Store the IEEE representation, not a JSON decimal (preserves -0.0 and
// subnormal values independently of the JSON parser's rounding mode).
#[derive(Debug, serde::Serialize, serde::Deserialize)]
enum StoredScalar {
    Null,
    Integer(i64),
    RealBits(u64),
    Text(String),
}

fn valid_names(columns: &[String]) -> bool {
    (2..=8).contains(&columns.len())
        && columns.iter().enumerate().all(|(i, c)| {
            !c.is_empty()
                && c.len() <= 255
                && !c.contains('\0')
                && !columns[..i].iter().any(|old| old.eq_ignore_ascii_case(c))
        })
}

impl ScalarPayload {
    fn valid(&self) -> bool {
        if !valid_names(&self.columns) || self.rows.len() > 256 {
            return false;
        }
        let mut budget = 65536 - self.columns.iter().map(String::len).sum::<usize>();
        let mut last = None;
        for row in &self.rows {
            if row.len() != self.columns.len() {
                return false;
            }
            let Some(StoredScalar::Integer(key)) = row.first() else {
                return false;
            };
            if last.is_some_and(|k| k >= *key) {
                return false;
            }
            last = Some(*key);
            for cell in row {
                let size = match cell {
                    StoredScalar::Null => 1,
                    StoredScalar::Integer(_) => 8,
                    StoredScalar::RealBits(b) if f64::from_bits(*b).is_finite() => 8,
                    StoredScalar::Text(s) if s.len() <= 4096 => s.len(),
                    _ => return false,
                };
                let Some(left) = budget.checked_sub(size) else {
                    return false;
                };
                budget = left;
            }
        }
        true
    }
}

pub(crate) struct ScalarTableHistory {
    key: Key,
    columns: Vec<String>,
    limit: u16,
}

impl ScalarTableHistory {
    pub(crate) fn from_verified(
        widget_birth: [u8; 32],
        workflow_revision: [u8; 32],
        connection_store_revision: [u8; 32],
        source_digest: [u8; 32],
        plan: &ScalarReportProjection,
    ) -> Option<Self> {
        use sha2::{Digest, Sha256};
        if !(1..=256).contains(&plan.limit)
            || plan.table.is_empty()
            || plan.table.len() > 255
            || plan.table.contains('\0')
            || !(1..=7).contains(&plan.additional.len())
            || plan.primary_key.len() > 255
            || plan.additional.iter().any(|s| s.len() > 255)
        {
            return None;
        }
        let columns: Vec<_> = std::iter::once(&plan.primary_key)
            .chain(&plan.additional)
            .cloned()
            .collect();
        if !valid_names(&columns) {
            return None;
        }
        let mut hash = Sha256::new();
        hash.update(b"datazen-workflow-scalar-terminal-plan-v4");
        hash.update(source_digest);
        hash.update(plan.limit.to_be_bytes());
        for name in std::iter::once(&plan.table).chain(&columns) {
            hash.update((name.len() as u32).to_be_bytes());
            hash.update(name.as_bytes());
        }
        Some(Self {
            key: Key {
                widget_birth,
                workflow_revision,
                connection_store_revision,
                sqlite_main_identity_digest: hash.finalize().into(),
            },
            columns,
            limit: plan.limit,
        })
    }

    pub(crate) fn publish(
        &self,
        root: &File,
        execution: Uuid,
        table: ScalarReportTable,
        current: impl Fn() -> bool,
    ) -> Option<()> {
        if !current()
            || execution.get_version_num() != 4
            || table.columns != self.columns
            || table.rows.len() > usize::from(self.limit)
        {
            return None;
        }
        let mut rows = Vec::with_capacity(table.rows.len());
        for row in table.rows {
            if row.len() != self.columns.len() {
                return None;
            }
            rows.push(
                row.into_iter()
                    .map(|cell| match cell {
                        ReportScalar::Null => StoredScalar::Null,
                        ReportScalar::Integer(n) => StoredScalar::Integer(n),
                        ReportScalar::Real(n) => StoredScalar::RealBits(n.to_bits()),
                        ReportScalar::Text(s) => StoredScalar::Text(s),
                    })
                    .collect(),
            );
        }
        let scalar = ScalarPayload {
            columns: table.columns,
            rows,
        };
        let completed_at_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_millis()
            .try_into()
            .ok()?;
        let terminal = Terminal {
            version: 4,
            key: self.key.clone(),
            execution,
            completed_at_ms,
            integer_rows: vec![],
            series: vec![],
            scalar: Some(scalar),
        };
        publish_checked(root, terminal, &current).ok()?;
        current().then_some(())
    }

    fn matches(&self, record: &Terminal) -> bool {
        record.version == 4
            && record.scalar.as_ref().is_some_and(|s| {
                s.columns == self.columns && s.rows.len() <= usize::from(self.limit)
            })
    }

    pub(crate) fn list(&self, root: &File, current: impl Fn() -> bool) -> Option<Vec<RunSummary>> {
        if !current() {
            return None;
        }
        let runs = list_matching(root, &self.key, true, |r| {
            self.matches(r).then_some(r.scalar.as_ref()?.rows.len())
        })
        .ok()?;
        current().then_some(runs)
    }

    pub(crate) fn read(
        &self,
        root: &File,
        execution: Uuid,
        current: impl Fn() -> bool,
    ) -> Option<ScalarReportTable> {
        if !current() || execution.get_version_num() != 4 {
            return None;
        }
        let record = read_bounded(root, execution, &self.key, true).ok()?;
        if !self.matches(&record) {
            return None;
        }
        let data = record.scalar?;
        let rows = data
            .rows
            .into_iter()
            .map(|row| {
                row.into_iter()
                    .map(|cell| match cell {
                        StoredScalar::Null => ReportScalar::Null,
                        StoredScalar::Integer(n) => ReportScalar::Integer(n),
                        StoredScalar::RealBits(b) => ReportScalar::Real(f64::from_bits(b)),
                        StoredScalar::Text(s) => ReportScalar::Text(s),
                    })
                    .collect()
            })
            .collect();
        current().then_some(ScalarReportTable {
            columns: data.columns,
            rows,
        })
    }
}

#[cfg(test)]
mod scalar_tests {
    use super::*;

    fn scope(birth: u8, limit: u16) -> ScalarTableHistory {
        ScalarTableHistory::from_verified(
            [birth; 32],
            [2; 32],
            [3; 32],
            [4; 32],
            &ScalarReportProjection {
                table: "sales".into(),
                primary_key: "id".into(),
                additional: vec!["value".into()],
                limit,
            },
        )
        .unwrap()
    }
    fn table(values: impl IntoIterator<Item = ReportScalar>) -> ScalarReportTable {
        ScalarReportTable {
            columns: vec!["id".into(), "value".into()],
            rows: values
                .into_iter()
                .enumerate()
                .map(|(i, v)| vec![ReportScalar::Integer(i as i64), v])
                .collect(),
        }
    }

    #[test]
    fn reopen_offline_preserves_scalar_types_bits_and_exact_owner() {
        use ReportScalar::*;
        let d = tempfile::tempdir().unwrap();
        let root = File::open(d.path()).unwrap();
        let s = scope(1, 256);
        let values = || {
            [
                Null,
                Integer(i64::MIN),
                Integer(i64::MAX),
                Real(-0.0),
                Real(f64::from_bits(1)),
                Text("文字\0\n".into()),
                Text("".into()),
            ]
        };
        let id = Uuid::new_v4();
        s.publish(&root, id, table(values()), || true).unwrap();
        let empty = Uuid::new_v4();
        s.publish(&root, empty, table([]), || true).unwrap();
        drop(root);
        let root = File::open(d.path()).unwrap();
        assert_eq!(s.list(&root, || true).unwrap().len(), 2);
        assert!(s.publish(&root, id, table([]), || true).is_none());
        let result = s.read(&root, id, || true).unwrap();
        assert_eq!(result.columns, table([]).columns);
        assert_eq!(result.rows, table(values()).rows);
        assert!(matches!(&result.rows[3][1], Real(n) if n.to_bits()==(-0.0_f64).to_bits()));
        assert!(s.read(&root, empty, || true).unwrap().rows.is_empty());
        assert!(scope(9, 256).read(&root, id, || true).is_none());
        assert!(scope(1, 12).list(&root, || true).unwrap().is_empty());
        let calls = std::cell::Cell::new(0);
        assert!(s
            .publish(&root, Uuid::new_v4(), table([]), || {
                calls.set(calls.get() + 1);
                calls.get() < 3
            })
            .is_none());
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 2);
    }
    #[test]
    fn malformed_shape_budget_and_nonfinite_are_refused_on_both_boundaries() {
        use ReportScalar::*;
        let d = tempfile::tempdir().unwrap();
        let root = File::open(d.path()).unwrap();
        let s = scope(1, 256);
        for input in [
            table([Real(f64::INFINITY)]),
            table([Text("x".repeat(4097))]),
            table((0..16).map(|_| Text("x".repeat(4096)))),
            table((0..257).map(|_| Null)),
            ScalarReportTable {
                columns: table([]).columns,
                rows: vec![vec![Null, Null]],
            },
        ] {
            assert!(s.publish(&root, Uuid::new_v4(), input, || true).is_none());
        }
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 0);
        let id = Uuid::new_v4();
        s.publish(&root, id, table([Integer(42)]), || true).unwrap();
        let path = d.path().join(event_name(&s.key, id));
        let good: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        for bad in [
            serde_json::json!([[{"Integer":0},{"RealBits":f64::NAN.to_bits()}]]),
            serde_json::json!([[{"Integer":0},{"Text":"x".repeat(4097)}]]),
            serde_json::json!([[{"Integer":0},{"Blob":"a"}]]),
            serde_json::json!([[{"Integer":0}]]),
            serde_json::Value::Array(
                (0..16)
                    .map(|i| serde_json::json!([{"Integer":i},{"Text":"x".repeat(4096)}]))
                    .collect(),
            ),
        ] {
            let mut doc = good.clone();
            doc["scalar"]["rows"] = bad;
            std::fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
            assert!(s.read(&root, id, || true).is_none());
            assert!(s.list(&root, || true).is_none());
        }
    }
}
