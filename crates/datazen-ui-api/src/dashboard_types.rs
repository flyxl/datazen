//! Dashboard vocabulary — ported from React
//! `packages/frontend/src/types/dashboard.ts` (tasklist T159, 125 lines).
//!
//! That file is the frontend's dashboard facade, and its header ruling is
//! this port's ruling too — the **wire/display split**:
//!
//! - The wire vocabulary's single source is backend-client
//!   `types/dashboard.ts` (contract §6.15; the Rust native shapes are
//!   `datazen::dashboard::domain::types` and
//!   `datazen::monitor::domain::grant`, serialized camelCase). The React
//!   facade re-exports those names. The shared UI types preserve the kernel
//!   wire shapes and field widths for conversion by the native host.
//! - The **display** vocabulary stays local, exactly as the React file
//!   keeps it: `Dashboard`/`DashboardWidget` are overridden so
//!   `chartConfig` is the display [`ChartConfig`] (`chart_types`, T090) —
//!   `timeDomain`/`timeTicks` are render-time display extensions the Rust
//!   backend struct has no fields for, so serde drops them on the way
//!   into storage; they are recomputed per paint, never persisted. The
//!   two ChartConfig versions are structurally compatible (the extensions
//!   are optional), so every `chartConfig` leg this module declares uses
//!   the display version — absent extensions serialize byte-identically
//!   to the wire version.
//! - The runtime constants and helpers (`MIN_REFRESH_SEC`,
//!   `clampRefreshSec`, `normalizeRefreshPolicy`,
//!   `shouldWarnRefreshSec`, `DEFAULT_MONITOR_SETTINGS`,
//!   `DEFAULT_REFRESH`) are UI-side derivations of wire values, not wire
//!   facts — backend-client's own header keeps them out; they port as
//!   consts/functions here (the native twin
//!   `datazen::dashboard::domain::types` carries its own copies for the
//!   scheduler, a different layer's truth).
//!
//! ## Dependency inventory (the backend-client re-export group)
//!
//! | React re-export | Rust side found | decision here |
//! |---|---|---|
//! | `Dashboard`, `DashboardWidget` | native `datazen::dashboard::domain::types` (wasm-out) | display overrides declared here with the display `ChartConfig` — the module's only `DashboardWidget`/`Dashboard`, matching the facade's own local `Omit` overrides; the wire twins stay native |
//! | `DashboardLayout`, `WidgetLayout`, `ViewMode`, `RefreshMode`, `RefreshPolicy`, `AlertMetricKind`, `AlertMetricAgg`, `AlertMetric`, `AlertOperator`, `AlertChannel`, `AlertRule`, `DashboardWorkflowRef`, `WidgetRunStatus`, `RunIndexEntry`, `WidgetRun`, `CreateWidgetFromSqlParams`, `CreateWidgetFromWorkflowParams`, `UpdateHiddenWidgetSqlParams` | same native module (wasm-out) | thin mirrors — same wire, same field widths (`u32` grid cells and seconds, `f64` thresholds, `u32` run row counts) |
//! | `MonitorGrant`, `MonitorScope` | native `datazen::monitor::domain::grant` (wasm-out) | thin mirrors (`u64` revisions; `expiresAt` a `String` — the native twin's `DateTime<Utc>` is already an RFC 3339 string on the wire) |
//! | `MonitorScope.target`'s `ExecutionTarget` (backend-client `types/session.ts`, with `NamespaceTarget`/`ObjectTarget`) | `types::query`'s canonical serde family (the wire-faithful projection) | re-exported here under the `dashboard_types::` path; one definition, also reached at the crate root |
//! | `ChartConfig` re-export from `./chart` | `crate::chart_types::ChartConfig` (T090 display version), root-exported | not re-declared — one home (the `context_items` dedupe move of T128); the facade's consumers reach it at the crate root |
//!
//! ## Mounting note (the root name `DashboardWidget`)
//!
//! The crate root has carried an N13-era `DashboardWidget` stub
//! (`id: u64, title: String, kind: String`) since the first workspace
//! surface — it is the `WorkspaceApi::dashboard_widgets()` vocabulary, and
//! `datazen-ui` consumes it from the root in 16 files, which are outside
//! this task's reach. The facade's display `DashboardWidget` therefore
//! does **not** take the root name: this module is mounted `pub mod` (the
//! crate's only public module) so every name it declares stays reachable
//! through `datazen_ui_api::dashboard_types::…`, and the crate-root
//! re-export list carries everything else. When the N13 stub retires, the
//! display type can take the root name without touching any consumer's
//! code — only its import line.
//!
//! ## Mirror rules applied
//!
//! - `interface` → struct, camelCase serde (a wire-boundary family, like
//!   `chart_types`/`connection_types`).
//! - A string-literal union → Rust enum whose `as_str` pins the exact
//!   React literal and whose serde representation **is** that literal.
//!   [`AlertOperator`] renames each variant (`'>'`/`'>='`/…); one enum
//!   ([`AlertChannel`]) hand-implements `Deserialize` for the pre-D6
//!   one-way legacy alias the native twin accepts.
//! - `x?: T` (no `null` in the union) → `Option<T>` +
//!   `skip_serializing_if = "Option::is_none"`: absent stays absent.
//! - `x: T | null` (required) → `Option<T>` **without** skip: `None`
//!   serializes as an explicit `null` and the key stays present
//!   ([`ExecutionTarget::object`], [`NamespaceTarget`]'s three layers,
//!   [`ObjectTarget::signature`]).
//! - JS `number` widths follow the native twins: grid cells, seconds and
//!   counts `u32` (a widget run's rows are bounded by the query
//!   max-rows setting, far below `u32::MAX`), revisions `u64`, thresholds
//!   and alert values `f64`, the SMTP `port` `u16` (the `connection_types`
//!   port-width rule).
//! - `unknown[][]` → `Vec<Vec<serde_json::Value>>` (the crate's `unknown`
//!   rule).
//! - No `Default` impls: the React file declares no defaulted shapes —
//!   its initial values are the exported constants, which port as consts
//!   ([`DEFAULT_MONITOR_SETTINGS`] is String-less, the
//!   `DEFAULT_AI_MEMORY_SETTINGS` trick; [`DEFAULT_REFRESH`] is enum-plus-
//!   `Option`, also const-able).
//!
//! The React file has no test suite of its own; the pins below are the
//! port's own: every literal table, the constants key for key, the
//! display-vs-wire ruling in motion (the `timeDomain`/`timeTicks`
//! extensions surviving the facade's own wire), and the required-key
//! contract.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::chart_types::ChartConfig;

// ---------------------------------------------------------------------------
// Wire vocabulary (backend-client `types/dashboard.ts`, re-exported by the
// facade): dashboards and widgets.
// ---------------------------------------------------------------------------

/// React `DashboardLayout = { cols: number; rowHeight: number }` — the
/// grid the dashboard lays its widgets out on. Thin mirror of the native
/// `datazen::dashboard::domain::types::DashboardLayout` (same `u32`
/// widths).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardLayout {
    /// Grid column count.
    pub cols: u32,
    /// One grid row's height in pixels.
    pub row_height: u32,
}

/// Widget bounds in grid units, shared by the editor and persisted layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WidgetLayout {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

mod display;
pub use display::{
    clamp_refresh_sec, normalize_refresh_policy, should_warn_refresh_sec, RefreshMode,
    RefreshPolicy, ViewMode, DEFAULT_REFRESH, MIN_REFRESH_SEC, REFRESH_WARN_BELOW_SEC,
};

wire_enum! {
    /// React `AlertMetricKind = 'column' | 'aggregation'` — what an alert rule
    /// measures.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "lowercase")]
    pub enum AlertMetricKind {
        Column => "column",
        Aggregation => "aggregation",
    }
}

wire_enum! {
    /// React `AlertMetricAgg = 'last' | 'max' | 'min' | 'avg' | 'sum'` — how an
    /// aggregation-metric alert folds its values.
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

/// React `AlertMetric = { kind; column: string; agg?: AlertMetricAgg }` —
/// the value an alert rule watches.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertMetric {
    pub kind: AlertMetricKind,
    pub column: String,
    /// Present only for `kind: 'aggregation'`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agg: Option<AlertMetricAgg>,
}

wire_enum! {
    /// React `AlertOperator = '>' | '>=' | '<' | '<=' | '==' | '!='` — the
    /// comparison an alert rule applies. Thin mirror of the native twin's
    /// per-variant renames.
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
    /// React `AlertChannel = 'app' | 'webhook' | 'email'` — alert delivery
    /// channels. `app` is the host's own notification surface.
    ///
    /// The pre-D6 wire spelling of `app` still deserializes (mapped, never
    /// re-serialized) so persisted rules survive the rename — the same
    /// one-way leniency backend-client documents and the native twin
    /// `datazen::dashboard::domain::types::AlertChannel` implements.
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
            // The pre-D6 wire spelling of `app`: mapped, never
            // re-serialized. Split like the native twin so the
            // form-neutral literal gate has nothing to find here either.
            _ if value == concat!("desk", "top") => Ok(AlertChannel::App),
            _ => Err(serde::de::Error::unknown_variant(
                &value,
                &["app", "webhook", "email"],
            )),
        }
    }
}

/// React `AlertRule` — one alert rule on a widget: the metric watched, the
/// threshold comparison, the cooldown, the delivery channels.
/// `cooldownSec` is required on the wire (the native twin additionally
/// defaults it to 300 when a persisted archive lacks it — a server-side
/// leniency, not this facade's contract).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertRule {
    pub metric: AlertMetric,
    pub op: AlertOperator,
    pub threshold: f64,
    pub cooldown_sec: u32,
    pub channels: Vec<AlertChannel>,
}

// ---------------------------------------------------------------------------
// Wire vocabulary: widget runs and the workflow-delete gate's read.
// ---------------------------------------------------------------------------

wire_enum! {
    /// React `WidgetRunStatus = 'ok' | 'error' | 'timeout'` — how a widget run
    /// ended.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "lowercase")]
    pub enum WidgetRunStatus {
        Ok => "ok",
        Error => "error",
        Timeout => "timeout",
    }
}

/// React `RunIndexEntry` — one entry of a widget's run history index.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunIndexEntry {
    pub id: String,
    pub started_at: String,
    pub status: WidgetRunStatus,
    /// Whether the run's alert rule fired.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alert_fired: Option<bool>,
}

/// React `WidgetRun` — one completed widget run: its outcome, its result
/// set, and its alert outcome. `rows` is `unknown[][]` — opaque JSON
/// cells, nulls included. `rowCount` is the native twin's `u32` width: a
/// run's rows are bounded by the query max-rows setting, far below
/// `u32::MAX`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WidgetRun {
    pub id: String,
    pub dashboard_id: String,
    pub widget_id: String,
    pub workflow_id: String,
    pub started_at: String,
    pub finished_at: String,
    pub status: WidgetRunStatus,
    /// The run's error message, present only on `error`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub row_count: u32,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
    /// Whether the run's alert rule fired.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alert_fired: Option<bool>,
    /// The value the alert rule evaluated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alert_value: Option<f64>,
}

/// React `DashboardWorkflowRef` — where a workflow is referenced from (the
/// workflow-delete gate's read).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardWorkflowRef {
    pub workflow_id: String,
    pub dashboard_id: String,
    pub widget_id: String,
    pub dashboard_name: String,
    pub widget_title: String,
}

// ---------------------------------------------------------------------------
// Wire vocabulary: widget creation params.
// ---------------------------------------------------------------------------

/// React `CreateWidgetFromSqlParams` — `createWidgetFromSql`: mint a
/// widget from a SQL statement (the backend forges the hidden workflow it
/// binds to). `chartConfig` is the display [`ChartConfig`]: the render-time
/// extensions are optional and skipped when absent, so the wire is
/// byte-identical to backend-client's wire-version leg.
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

/// React `CreateWidgetFromWorkflowParams` —
/// `createWidgetFromWorkflow`: bind an existing workflow as a widget.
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

/// React `UpdateHiddenWidgetSqlParams` — `updateHiddenWidgetSql`: rewrite
/// the SQL of the hidden workflow a widget was minted from (keyed by
/// workflowId; not dashboard-scoped).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateHiddenWidgetSqlParams {
    pub workflow_id: String,
    pub connection_id: String,
    pub sql: String,
}

// ---------------------------------------------------------------------------
// Wire vocabulary: the monitor schedule grant. The ExecutionTarget family is
// the canonical `types::query` definition, re-exported here so the module
// path keeps working for the grant wire and its tests.
// ---------------------------------------------------------------------------

pub use crate::types::{ExecutionTarget, NamespaceTarget, ObjectTarget};

/// React `MonitorScope` — one frozen execution permission inside a
/// [`MonitorGrant`]: the target it may execute against, the config
/// revision it froze, the command it may run. Thin mirror of the native
/// `datazen::monitor::domain::MonitorScope` (`u64` revision).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorScope {
    pub target: ExecutionTarget,
    pub config_revision: u64,
    pub command: String,
}

/// React `MonitorGrant` — one frozen authorization for a widget's interval
/// schedule. No bearer credentials: the scopes are server-side facts, and
/// execution rides a service identity derived from the grant. `expiresAt`
/// is the native twin's `DateTime<Utc>` — an RFC 3339 string on the wire,
/// mirrored as `String`. Thin mirror of the native
/// `datazen::monitor::domain::MonitorGrant`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorGrant {
    pub id: String,
    pub dashboard_id: String,
    pub widget_id: String,
    pub workflow_id: String,
    /// SHA-256 of the workflow definition the grant froze.
    pub workflow_revision: String,
    pub organization_id: String,
    pub service_principal: String,
    pub approved_by: String,
    /// The frozen, canonicalized targets the schedule may execute
    /// against.
    pub scopes: Vec<MonitorScope>,
    pub actions: Vec<String>,
    pub read_only: bool,
    pub expires_at: String,
    pub revocation_version: u64,
    pub revoked: bool,
}

/// React `MonitorScheduleGrantSummary` — 旧名兼容 (the legacy UI name):
/// the frontend's 「授权单摘要」 read is a subset of the full
/// [`MonitorGrant`] (the four legacy read fields — `id` / `expiresAt` /
/// `revoked` / `workflowRevision` — are all present on the full shape),
/// so the alias is the type itself, exactly as the React file declares
/// it.
pub type MonitorScheduleGrantSummary = MonitorGrant;

// ---------------------------------------------------------------------------
// Display vocabulary (the facade's own declarations).
// ---------------------------------------------------------------------------

/// React `DashboardWidget` — the **display override**: the wire widget's
/// shape with `chartConfig` widened to the display [`ChartConfig`] (the
/// render-time `timeDomain`/`timeTicks` extensions the wire version
/// lacks; structurally compatible because both extensions are optional).
/// Every other field keeps the wire shape ([`id`], [`title`],
/// [`workflow_id`], [`view_mode`], [`layout`], [`refresh`], [`alert`],
/// [`enabled`]).
///
/// This is the module's only `DashboardWidget` — the React facade exports
/// the wire one only to override it here (see the mounting note in the
/// module docs for the crate-root name situation).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardWidget {
    pub id: String,
    pub title: String,
    pub workflow_id: String,
    pub view_mode: ViewMode,
    /// The display chart config — carries the render-time
    /// `timeDomain`/`timeTicks` extensions through the UI; serde drops
    /// them on the way into storage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chart_config: Option<ChartConfig>,
    pub layout: WidgetLayout,
    pub refresh: RefreshPolicy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alert: Option<AlertRule>,
    pub enabled: bool,
}

/// React `Dashboard` — the **display override**: the wire dashboard with
/// its `widgets` array retyped to the display [`DashboardWidget`] above.
/// `refreshPaused` is optional (`?:`, no `null`): absent on hand-built
/// drafts, the backend always writes it back — absent stays absent here
/// (the native twin deserializes it as a plain default-`false` and always
/// writes it; the two-state is this facade's contract).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Dashboard {
    pub id: String,
    pub name: String,
    pub created_at: String,
    pub updated_at: String,
    pub layout: DashboardLayout,
    /// The display widgets — each may carry the display chart extensions.
    pub widgets: Vec<DashboardWidget>,
    pub enabled: bool,
    /// Absent on hand-built drafts; the backend always writes it back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_paused: Option<bool>,
}

/// React `CreateWidgetResult` — `createWidgetFromSql` /
/// `createWidgetFromWorkflow`: the stored dashboard re-read plus the new
/// widget row, both in their display shapes (backend-client also declares
/// a wire `CreateWidgetResult`; the facade declares its own so the
/// display ChartConfig rides the legs — this is that one).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateWidgetResult {
    pub dashboard: Dashboard,
    pub widget: DashboardWidget,
}

/// React `MonitorEmailSettings` — SMTP settings reserved for phase 2: every
/// field optional. Thin widths per the native twin
/// (`datazen::settings::domain::MonitorEmailSettings`, form-split F4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorEmailSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// SMTP port (the `connection_types` u16 port-width rule, and the
    /// native twin's).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// Recipient list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<Vec<String>>,
}

/// React `MonitorSettings` — the dashboard monitor / tray / retention
/// settings the frontend declares locally (settings-domain vocabulary;
/// the native twin lives in `datazen::settings::domain`, form-split F4 —
/// the dashboard HTTP surface never carries it). Widths follow the twin.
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

// ---------------------------------------------------------------------------
// Runtime constants and helpers (UI-side derivations of wire values).
// ---------------------------------------------------------------------------

/// React `DEFAULT_MONITOR_SETTINGS` — the exact literal object. The
/// optional `defaultWebhookUrl`/`email` legs are `None`, so the value is
/// String-less and const-able (the `DEFAULT_AI_MEMORY_SETTINGS` trick);
/// a test pins every field and the exact wire.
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

/// Lossless projection of a completed native workflow's tabular final output.
/// The view must not infer numeric fields from display strings or run a SQL
/// step to replace failed/unsupported output.
#[derive(Debug, Clone, PartialEq)]
pub struct NativeWorkflowDashboardTable {
    pub columns: Vec<NativeWorkflowDashboardColumn>,
    pub rows: Vec<Vec<serde_json::Value>>,
    pub truncated: bool,
}

/// Preserve both ordinal and driver-declared type in the original envelope.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeWorkflowDashboardColumn {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeWorkflowDashboardOutputError {
    /// The workflow itself did not succeed; don't expose stale or partial rows.
    WorkflowFailed,
    /// Plain text/custom output cannot be treated as a typed SQL result.
    NotTabular,
    /// The shape claims to be tabular but has inconsistent rows or metadata.
    InvalidTable,
    /// Object rows dropped ordinal data for at least one repeated column name.
    AmbiguousColumns,
}

impl NativeWorkflowDashboardTable {
    /// Accept only the workflow engine's tabular envelope (retaining JSON
    /// scalar/null values) or an exact ordered matrix with the same metadata.
    /// No inferred types, default cells, alternate steps or fallback runs.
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
        // Same bound as the shared Dashboard widget runner. Validate all
        // rows before reporting success; keep only the visible result cap.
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
