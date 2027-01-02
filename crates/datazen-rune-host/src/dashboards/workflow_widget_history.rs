//! Private, append-only Workflow table terminal results. Never used to publish
//! an active widget result without an independently revalidated current key.

mod report_execution;
mod typed_history;

pub(crate) use report_execution::{manual_report_source_revision, RunIntent};
pub(crate) use typed_history::{IntegerTableHistory, ScalarTableHistory};

#[cfg(test)]
use datazen_driver_api::retained_report::{
    IntegerReportProjection, IntegerReportTable, ReportScalar, ScalarReportProjection,
    ScalarReportTable,
};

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
    // Keep previous on-disk history readable for all source types.
    #[serde(rename = "sqlite_main_identity_digest")]
    source_identity_digest: [u8; 32],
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
        digest.update(self.source_identity_digest);
        let mut name = String::from("workflow-widget-run-v2-");
        for byte in digest.finalize() {
            let _ = write!(&mut name, "{byte:02x}");
        }
        name.push('-');
        name
    }

    fn from_observations(
        widget_birth: [u8; 32],
        source_revision: [u8; 32],
        connection_store_revision: [u8; 32],
        file_identity: &str,
    ) -> Self {
        use sha2::{Digest, Sha256};
        let mut digest = Sha256::new();
        digest.update(b"datazen-workflow-projection-main-file-id-v1");
        digest.update(file_identity.as_bytes());
        Self {
            widget_birth,
            workflow_revision: source_revision,
            connection_store_revision,
            source_identity_digest: digest.finalize().into(),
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
mod tests;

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

#[cfg(test)]
mod scalar_tests;
