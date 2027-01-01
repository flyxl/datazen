//! Shared SQL table-preview result and row-count provenance.

use serde::{Deserialize, Serialize};

/// How the row count is obtained, not whether to display a stale cached count.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CountStrategy {
    /// The requested count is exact.
    #[default]
    Exact,
    /// A catalog or planner supplies only an estimate.
    Estimated,
    /// This read cannot provide a row count.
    Unsupported,
}

impl CountStrategy {
    /// The established wire literal and the UI label suffix.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::Estimated => "estimated",
            Self::Unsupported => "unsupported",
        }
    }
}

/// Statements the table read would run, not statements run by the preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableReadPreviewSql {
    /// Paged by default, or the entire result when the preview requests it.
    pub data_sql: String,
    /// Absent when this read does not run a count.
    pub count_sql: Option<String>,
    /// Always present: exact fallback if the estimate is unavailable.
    pub exact_count_sql: String,
    pub count_kind: CountStrategy,
}
