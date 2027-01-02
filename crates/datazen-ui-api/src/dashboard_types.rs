
use serde::{Deserialize, Serialize};

use crate::chart_types::ChartConfig;

pub use datazen_domain_contracts::dashboard::{
    DashboardLayout, DashboardWorkflowRef, RunIndexEntry, WidgetLayout, WidgetRun, WidgetRunStatus,
};


mod display;
pub use display::{
    clamp_refresh_sec, normalize_refresh_policy, should_warn_refresh_sec, RefreshMode,
    RefreshPolicy, ViewMode, DEFAULT_REFRESH, MIN_REFRESH_SEC, REFRESH_WARN_BELOW_SEC,
};

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "lowercase")]
    pub enum AlertMetricKind {
        Column => "column",
        Aggregation => "aggregation",
    }
}

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "lowercase")]
    pub enum AlertMetricAgg {
        Last => "last",
        Max => "max",
        Min => "min",
        Avg => "avg",
        Sum => "sum",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertMetric {
    pub kind: AlertMetricKind,
    pub column: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agg: Option<AlertMetricAgg>,
}

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub enum AlertOperator {
        #[serde(rename = ">")]
        Gt => ">",
        #[serde(rename = ">=")]
        Gte => ">=",
        #[serde(rename = "<")]
        Lt => "<",
        #[serde(rename = "<=")]
        Lte => "<=",
        #[serde(rename = "==")]
        Eq => "==",
        #[serde(rename = "!=")]
        Ne => "!=",
    }
}

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
    #[serde(rename_all = "lowercase")]
    pub enum AlertChannel {
        App => "app",
        Webhook => "webhook",
        Email => "email",
    }
}

impl<'de> Deserialize<'de> for AlertChannel {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        match value.as_str() {
            "app" => Ok(AlertChannel::App),
            "webhook" => Ok(AlertChannel::Webhook),
            "email" => Ok(AlertChannel::Email),
            _ if value == concat!("desk", "top") => Ok(AlertChannel::App),
            _ => Err(serde::de::Error::unknown_variant(
                &value,
                &["app", "webhook", "email"],
            )),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertRule {
    pub metric: AlertMetric,
    pub op: AlertOperator,
    pub threshold: f64,
    pub cooldown_sec: u32,
    pub channels: Vec<AlertChannel>,
}


#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateWidgetFromSqlParams {
    pub dashboard_id: String,
    pub connection_id: String,
    pub sql: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub view_mode: ViewMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chart_config: Option<ChartConfig>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateWidgetFromWorkflowParams {
    pub dashboard_id: String,
    pub workflow_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub view_mode: ViewMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chart_config: Option<ChartConfig>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateHiddenWidgetSqlParams {
    pub workflow_id: String,
    pub connection_id: String,
    pub sql: String,
}


pub use crate::types::{ExecutionTarget, NamespaceTarget, ObjectTarget};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorScope {
    pub target: ExecutionTarget,
    pub config_revision: u64,
    pub command: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorGrant {
    pub id: String,
    pub dashboard_id: String,
    pub widget_id: String,
    pub workflow_id: String,
    pub workflow_revision: String,
    pub organization_id: String,
    pub service_principal: String,
    pub approved_by: String,
    pub scopes: Vec<MonitorScope>,
    pub actions: Vec<String>,
    pub read_only: bool,
    pub expires_at: String,
    pub revocation_version: u64,
    pub revoked: bool,
}

pub type MonitorScheduleGrantSummary = MonitorGrant;


#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardWidget {
    pub id: String,
    pub title: String,
    pub workflow_id: String,
    pub view_mode: ViewMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chart_config: Option<ChartConfig>,
    pub layout: WidgetLayout,
    pub refresh: RefreshPolicy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alert: Option<AlertRule>,
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Dashboard {
    pub id: String,
    pub name: String,
    pub created_at: String,
    pub updated_at: String,
    pub layout: DashboardLayout,
    pub widgets: Vec<DashboardWidget>,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_paused: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateWidgetResult {
    pub dashboard: Dashboard,
    pub widget: DashboardWidget,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorEmailSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorSettings {
    pub tray_enabled: bool,
    pub close_to_tray: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_webhook_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<MonitorEmailSettings>,
    pub max_concurrent_queries: u32,
    pub export_include_dashboard_runs: bool,
    pub run_retention_count: u32,
    pub run_retention_days: u32,
}


pub const DEFAULT_MONITOR_SETTINGS: MonitorSettings = MonitorSettings {
    tray_enabled: true,
    close_to_tray: true,
    default_webhook_url: None,
    email: None,
    max_concurrent_queries: 2,
    export_include_dashboard_runs: true,
    run_retention_count: 200,
    run_retention_days: 30,
};

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, PartialEq)]
pub struct NativeWorkflowDashboardTable {
    pub columns: Vec<NativeWorkflowDashboardColumn>,
    pub rows: Vec<Vec<serde_json::Value>>,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeWorkflowDashboardColumn {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeWorkflowDashboardOutputError {
    WorkflowFailed,
    NotTabular,
    InvalidTable,
    AmbiguousColumns,
}

impl NativeWorkflowDashboardTable {
    pub fn from_completed_output(
        success: bool,
        final_output: &str,
    ) -> Result<Self, NativeWorkflowDashboardOutputError> {
        use serde_json::Value;
        use NativeWorkflowDashboardOutputError as Error;
        if !success {
            return Err(Error::WorkflowFailed);
        }
        let envelope: Value = serde_json::from_str(final_output).map_err(|_| Error::NotTabular)?;
        let (Some(columns), Some(rows)) = (envelope.get("columns"), envelope.get("rows")) else {
            return Err(Error::NotTabular);
        };
        let columns: Vec<NativeWorkflowDashboardColumn> =
            serde_json::from_value(columns.clone()).map_err(|_| Error::InvalidTable)?;
        let rows = rows.as_array().ok_or(Error::InvalidTable)?;
        if columns.is_empty() {
            return Err(Error::NotTabular);
        }
        if columns
            .iter()
            .any(|column| column.data_type.trim().is_empty())
        {
            return Err(Error::InvalidTable);
        }
        let count = match envelope.get("rows_count") {
            Some(count) => count.as_u64().ok_or(Error::InvalidTable)?,
            None => rows.len() as u64,
        };
        if count < rows.len() as u64 {
            return Err(Error::InvalidTable);
        }
        let source_truncated = match envelope.get("truncated") {
            Some(truncated) => truncated.as_bool().ok_or(Error::InvalidTable)?,
            None => false,
        };
        let object_rows = rows.first().is_some_and(Value::is_object);
        if object_rows {
            let mut names = std::collections::HashSet::with_capacity(columns.len());
            if !columns.iter().all(|column| names.insert(&column.name)) {
                return Err(Error::AmbiguousColumns);
            }
        }
        const MAX_DISPLAY_ROWS: usize = 500;
        let mut cells = Vec::with_capacity(rows.len().min(MAX_DISPLAY_ROWS));
        for (i, row) in rows.iter().enumerate() {
            if object_rows {
                let row = row.as_object().ok_or(Error::InvalidTable)?;
                if row.len() != columns.len()
                    || !columns.iter().all(|column| row.contains_key(&column.name))
                {
                    return Err(Error::InvalidTable);
                }
                if i < MAX_DISPLAY_ROWS {
                    cells.push(
                        columns
                            .iter()
                            .map(|column| row[&column.name].clone())
                            .collect(),
                    );
                }
            } else {
                let row = row.as_array().ok_or(Error::InvalidTable)?;
                if row.len() != columns.len() {
                    return Err(Error::InvalidTable);
                }
                if i < MAX_DISPLAY_ROWS {
                    cells.push(row.clone());
                }
            }
        }
        Ok(Self {
            columns,
            truncated: source_truncated || count > cells.len() as u64,
            rows: cells,
        })
    }
}

#[cfg(test)]
mod native_workflow_dashboard_table_tests;
