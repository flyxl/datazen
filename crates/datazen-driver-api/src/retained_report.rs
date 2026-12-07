//! Bounded, driver-neutral report reads. These plans contain data, not SQL.
use crate::{ConnectionHandle, DriverError};

/// Stable optional-port refusal reason for a source that the ordinary
/// connection lifecycle has not initialized. Dashboard must not initialize it.
pub const SOURCE_NEEDS_INITIALIZATION: &str = "The read-only report source is not initialized.";


#[derive(Clone, Debug, PartialEq)]
pub enum ReportNumber {
    Integer(i64),
    Real(f64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReportRow {
    pub label: String,
    pub value: ReportNumber,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ReportSelect {
    Literal(ReportRow),
    /// Ordered by label then value ascending, limited to 1..=256 rows.
    Columns { table: String, label: String, value: String, limit: u16 },
}

/// Bounded typed plan, not raw SQL. The first output column is the ascending
/// integer primary key; subsequent columns are nullable integers in order.
pub struct IntegerReportProjection {
    pub table: String,
    pub primary_key: String,
    pub additional: Vec<String>,
    pub limit: u16,
}

/// Exact integer/null cells, including zero rows with their column names.
pub struct IntegerReportTable {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Option<i64>>>,
}

/// Exact scalar projection of ordinary columns after an ascending integer key.
pub struct ScalarReportProjection {
    pub table: String,
    pub primary_key: String,
    pub additional: Vec<String>,
    pub limit: u16,
}

#[derive(Debug, PartialEq)]
pub enum ReportScalar {
    Null,
    Integer(i64),
    Real(f64),
    Text(String),
}

/// Columns are key first, followed by additional columns in requested order.
pub struct ScalarReportTable {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<ReportScalar>>,
}

pub struct RetainedScalarTableReceipt {
    pub table: ScalarReportTable,
    pub reader: Box<dyn RetainedReportRead>,
}

/// The very reader that performed the projection, retained for terminal
/// identity revalidation; not a fresh proof obtained after the read.
pub struct RetainedTableReceipt {
    pub table: IntegerReportTable,
    pub reader: Box<dyn RetainedReportRead>,
}

/// Opaque authority captured from a live session at open time, before a
/// report is selected. Implementations must reject a changed physical source
/// and must never reconnect. Capturing it must not initialize the source.
#[async_trait::async_trait]
pub trait RetainedReportSource: Send + Sync {
    async fn open(&self, handle: &ConnectionHandle)
        -> Result<Box<dyn RetainedReportRead>, DriverError>;
}

/// Continuity of a previously verified result. Cannot execute, reopen or publish.
pub trait RetainedReportDisplay: Send + Sync {
    fn current_history_identity(&self) -> Option<[u8; 32]>;
}

/// Created from a checked live driver claim. No authority to open a new session.
#[async_trait::async_trait]
pub trait RetainedReportRead: Send + Sync {
    /// Consume an unexpired reader at terminal delivery. Implementations must
    /// transfer its observation, never recapture a possibly replaced source.
    fn into_display(self: Box<Self>) -> Option<Box<dyn RetainedReportDisplay>> { None }

    /// Verify the projection's exact column names using only metadata on the
    /// existing retained handle. Never prepare or read the report rows.
    async fn preview_scalar_columns(&self, _handle: &ConnectionHandle, _plan: &ScalarReportProjection)
        -> Result<Vec<String>, DriverError> {
        Err(DriverError::NotSupported("Retained report column preview is unavailable.".into()))
    }

    /// Exact scalar storage classes, never coerced to strings or numbers.
    /// At most 8 columns and 256 rows; 4096 UTF-8 bytes per text cell and
    /// 65536 bytes total (column names, then text bytes, 1/null, 8/number).
    async fn read_scalar_table(self: Box<Self>, _handle: &ConnectionHandle, _plan: &ScalarReportProjection)
        -> Result<RetainedScalarTableReceipt, DriverError> {
        Err(DriverError::NotSupported("Retained scalar table reports are unavailable.".into()))
    }

    /// Optional bounded table mode: never silently run a different query.
    async fn read_integer_table(self: Box<Self>, _handle: &ConnectionHandle, _plan: &IntegerReportProjection)
        -> Result<RetainedTableReceipt, DriverError> {
        Err(DriverError::NotSupported("Retained integer table reports are unavailable.".into()))
    }

    /// Opaque physical incarnation for persisted history. No path, query, or
    /// reconnect. None means history publication and reopen are unavailable.
    fn current_history_identity(&self) -> Option<[u8; 32]> { None }

    /// Non-blocking physical proof recheck for terminal delivery.
    fn still_current(&self) -> bool;

    async fn read(&self, handle: &ConnectionHandle, plan: &ReportSelect)
        -> Result<Vec<ReportRow>, DriverError>;
}

