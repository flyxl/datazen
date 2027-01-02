//! Shared dashboard geometry, configuration values and recorded-run values.
//! Chart display extensions and scheduling decisions belong to their actual owners.
use serde::{Deserialize, Serialize};

mod refresh;
pub use refresh::{
    clamp_refresh_sec, parse_refresh_mode, parse_view_mode, refresh_mode_str, view_mode_str,
    RefreshMode, RefreshPolicy, ViewMode, DEFAULT_REFRESH, MIN_REFRESH_SEC, REFRESH_WARN_BELOW_SEC,
};

/// Dashboard grid column count and row height (pixels).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DashboardLayout {
    pub cols: u32,
    pub row_height: u32,
}

/// Widget geometry in grid units.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WidgetLayout {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// Completed run outcome.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum WidgetRunStatus {
    Ok,
    Error,
    Timeout,
}

impl WidgetRunStatus {
    /// The exact wire spelling.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Error => "error",
            Self::Timeout => "timeout",
        }
    }

    /// Compatibility picker/display conversion; unknown text never claims
    /// success. Stored or remote records still use strict serde decoding.
    pub fn from_str(value: &str) -> Self {
        [Self::Ok, Self::Timeout]
            .into_iter()
            .find(|status| status.as_str() == value)
            .unwrap_or(Self::Error)
    }
}

/// One completed run; retained cells remain opaque JSON values.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WidgetRun {
    pub id: String,
    pub dashboard_id: String,
    pub widget_id: String,
    pub workflow_id: String,
    pub started_at: String,
    pub finished_at: String,
    pub status: WidgetRunStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub row_count: u32,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<serde_json::Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alert_fired: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alert_value: Option<f64>,
}

/// Exact persisted workflow reference used by the delete gate.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DashboardWorkflowRef {
    pub workflow_id: String,
    pub dashboard_id: String,
    pub widget_id: String,
    pub dashboard_name: String,
    pub widget_title: String,
}

/// One metadata-only entry in a widget run history index.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RunIndexEntry {
    pub id: String,
    pub started_at: String,
    pub status: WidgetRunStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alert_fired: Option<bool>,
}

#[cfg(test)]
mod tests;
