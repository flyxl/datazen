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

/// Opaque authority captured from a live session at open time, before a
/// report is selected. Implementations must reject a changed physical source
/// and must never reconnect. Capturing it must not initialize the source.
#[async_trait::async_trait]
pub trait RetainedReportSource: Send + Sync {
    async fn open(&self, handle: &ConnectionHandle)
        -> Result<Box<dyn RetainedReportRead>, DriverError>;
}

/// Created from a checked live driver claim. No authority to open a new session.
#[async_trait::async_trait]
pub trait RetainedReportRead: Send + Sync {
    /// Non-blocking physical proof recheck for terminal delivery.
    fn still_current(&self) -> bool;

    async fn read(&self, handle: &ConnectionHandle, plan: &ReportSelect)
        -> Result<Vec<ReportRow>, DriverError>;
}

