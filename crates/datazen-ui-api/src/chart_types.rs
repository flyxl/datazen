//! Chart vocabulary — ported from React
//! `packages/frontend/src/types/chart.ts` (tasklist T090, 61 lines).
//!
//! The chart pipeline's contracts in one small file: the three exported
//! string-literal unions ([`ChartType`], [`AggregationType`],
//! [`InferredFieldType`]), the column descriptors field inference reads
//! ([`ChartField`]), the chart panel config ([`ChartConfig`], with the
//! optional numeric-time-axis display extension), the recommendation
//! payload ([`ChartRecommendation`]), and the dynamic per-row shape the
//! chart transform feeds renderers ([`ChartDataPoint`]). Pure contracts
//! — no IO, no state, so the module compiles for wasm32 exactly like its
//! siblings.
//!
//! ## Mirror rules applied
//!
//! - A React string-literal union becomes a Rust enum whose `as_str`
//!   pins the exact React literal, and whose serde representation
//!   **is** that literal (the wire the frontend speaks is the React
//!   spelling). `ChartConfig.sortBy`'s inline union
//!   (`'x_asc' | 'x_desc' | 'y_asc' | 'y_desc' | 'none'`) gets the same
//!   treatment as the named enum [`ChartSortBy`] — the same move
//!   `ai_types::write` made for the audit `decision` union. The full
//!   literal tables are pinned by tests, one row per variant.
//! - `interface` → struct; optional (`?:`) fields (`distinctCount`,
//!   `sampleValues`, `timeDomain`, `timeTicks`) become `Option` with
//!   `#[serde(default, skip_serializing_if = "Option::is_none")]` so an
//!   absent key round-trips as an absent key.
//! - Required-but-nullable fields (`xAxis`/`groupBy`: `string | null`
//!   with no `?`) keep the null shape: `Option` **without**
//!   `skip_serializing_if`, so `None` serializes as an explicit `null`
//!   and the key stays present — React's `DEFAULT_CHART_CONFIG` writes
//!   `xAxis: null`, and a pin test asserts that exact wire.
//! - JS `number` follows the crate's double precedent (`ai_sessions`'
//!   `iso_from_epoch_ms`): `confidence`, `timeDomain`, and `timeTicks`
//!   are `f64`. `distinctCount` is a count → `u64` (the `useCount` /
//!   `rowCount` precedent).
//! - `sampleValues?: unknown[]` → `Option<Vec<serde_json::Value>>` —
//!   the crate's `unknown` rule: opaque `Value`, nulls included.
//! - `ChartDataPoint`'s index signature `[key: string]: string |
//!   number | null` becomes a newtype over `BTreeMap<String,
//!   ChartDataPointValue>` with `#[serde(transparent)]`, so the wire
//!   stays a plain JSON object; the closed value union gets its own
//!   untagged enum ([`ChartDataPointValue`]). JS object key order is
//!   insertion order, but the transform reads points by column key and
//!   never observes object order, so `BTreeMap`'s sorted iteration is
//!   inert on the semantic while keeping construction deterministic
//!   (two points built in different orders compare equal).
//! - `DEFAULT_CHART_CONFIG` holds a `String` (`colorScheme: 'default'`)
//!   and so cannot be a `const` (the `DEFAULT_AI_MEMORY_SETTINGS`
//!   trick only works for String-less literals); it ports as a
//!   hand-written `Default` implementation whose every field is pinned
//!   by a test — `ChartConfig::default()` serializes to the React
//!   literal object, key for key.
//!
//! The display-vs-wire split React documents next door in
//! `types/dashboard.ts`: `timeDomain`/`timeTicks` are rendering-time
//! *display* extensions — present on this (display) version of
//! `ChartConfig`, absent on the backend's wire version, structurally
//! compatible because both extensions are optional. This module
//! mirrors the display version `types/chart.ts` declares.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

wire_enum! {
    /// React `ChartType = 'bar' | 'line' | 'pie' | 'scatter' | 'area'` — the
    /// renderer family a chart panel uses.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum ChartType {
        Bar => "bar",
        Line => "line",
        Pie => "pie",
        Scatter => "scatter",
        Area => "area",
    }
}

impl ChartType {
    /// Display order used by the chart picker.
    pub const ALL: [Self; 5] = [Self::Bar, Self::Line, Self::Pie, Self::Scatter, Self::Area];

    /// Parse a picker value, using the default chart for an unknown choice.
    /// Deserialization remains strict for persisted configurations.
    pub fn from_str(value: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|kind| kind.as_str() == value)
            .unwrap_or_default()
    }
}

impl Default for ChartType {
    /// React's `DEFAULT_CHART_CONFIG.chartType` is `'bar'`.
    fn default() -> Self {
        Self::Bar
    }
}

wire_enum! {
    /// React `AggregationType = 'none' | 'sum' | 'avg' | 'count' | 'min' |
    /// 'max' | 'distinct_count'` — how a series folds its rows. The `'none'`
    /// variant is named for the React literal, not for `Option::None`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum AggregationType {
        None => "none",
        Sum => "sum",
        Avg => "avg",
        Count => "count",
        Min => "min",
        Max => "max",
        DistinctCount => "distinct_count",
    }
}

impl Default for AggregationType {
    /// React's `DEFAULT_CHART_CONFIG.aggregation` is `'none'`.
    fn default() -> Self {
        Self::None
    }
}

wire_enum! {
    /// React `InferredFieldType = 'numeric' | 'datetime' | 'categorical' |
    /// 'boolean' | 'unknown'` — the role the chart field inference assigns a
    /// column.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum InferredFieldType {
        Numeric => "numeric",
        Datetime => "datetime",
        Categorical => "categorical",
        Boolean => "boolean",
        Unknown => "unknown",
    }
}

wire_enum! {
    /// React `ChartConfig.sortBy`'s inline union
    /// `'x_asc' | 'x_desc' | 'y_asc' | 'y_desc' | 'none'` — how the rendered
    /// series are ordered. React declares it inline with no exported name;
    /// the mirror gives it one.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum ChartSortBy {
        XAsc => "x_asc",
        XDesc => "x_desc",
        YAsc => "y_asc",
        YDesc => "y_desc",
        None => "none",
    }
}

impl Default for ChartSortBy {
    /// React's `DEFAULT_CHART_CONFIG.sortBy` is `'none'`.
    fn default() -> Self {
        Self::None
    }
}

/// React `ChartField` — one column as the chart field inference sees it:
/// the declared type, the inferred role, and optional profile evidence.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartField {
    pub name: String,
    /// The column's declared SQL type, driver spelling verbatim.
    pub data_type: String,
    pub inferred_type: InferredFieldType,
    /// Optional distinct count from column profiling.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distinct_count: Option<u64>,
    /// Optional sample values — React `unknown[]`, opaque JSON here
    /// (nulls included).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_values: Option<Vec<Value>>,
}

/// React `ChartConfig` — the chart panel's settings. `xAxis`/`groupBy`
/// are required-but-nullable (`string | null` with no `?`): they
/// serialize as an explicit `null` when `None` — no
/// `skip_serializing_if`, so the keys stay present on the wire.
/// `timeDomain`/`timeTicks` are the optional display extension (see
/// module docs).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartConfig {
    pub chart_type: ChartType,
    pub x_axis: Option<String>,
    pub y_axes: Vec<String>,
    pub group_by: Option<String>,
    pub aggregation: AggregationType,
    pub sort_by: ChartSortBy,
    pub show_legend: bool,
    pub show_grid: bool,
    pub show_values: bool,
    pub color_scheme: String,
    /// Optional: render the X axis as a numeric time axis (`HH:mm:ss`).
    /// `timeDomain` pins the displayed data range `[startMs, endMs]` —
    /// the two ends of the rolling window. While set, the chart uses
    /// `type="number" scale="time" domain`, draws no data points, and
    /// disables animation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_domain: Option<(f64, f64)>,
    /// Optional: explicit ticks, in the same unit as `timeDomain` (ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_ticks: Option<Vec<f64>>,
}

impl ChartConfig {
    /// Change only the chart type, preserving the axes and display options.
    pub fn chart_type(mut self, chart_type: ChartType) -> Self {
        self.chart_type = chart_type;
        self
    }
}

impl Default for ChartConfig {
    /// React `DEFAULT_CHART_CONFIG` — the exact literal object. A
    /// `String` field (`colorScheme: 'default'`) rules out a `const`,
    /// and `showLegend`/`showGrid` being `true` rules out a derived
    /// `Default` (bools would fold to `false`), so the hand-written
    /// impl is the port; a test pins every field.
    fn default() -> Self {
        Self {
            chart_type: ChartType::Bar,
            x_axis: None,
            y_axes: Vec::new(),
            group_by: None,
            aggregation: AggregationType::None,
            sort_by: ChartSortBy::None,
            show_legend: true,
            show_grid: true,
            show_values: false,
            color_scheme: String::from("default"),
            time_domain: None,
            time_ticks: None,
        }
    }
}

/// React `ChartRecommendation` — one candidate the chart recommender
/// proposes for a dataset. `xAxis`/`groupBy` are required-but-nullable
/// (`string | null` without `?`): they serialize as an explicit `null`
/// when `None`, keys present.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartRecommendation {
    pub chart_type: ChartType,
    pub x_axis: Option<String>,
    pub y_axes: Vec<String>,
    pub group_by: Option<String>,
    pub aggregation: AggregationType,
    /// How sure the recommender is (`0.0`–`1.0`).
    pub confidence: f64,
    /// Human-readable justification shown with the candidate.
    pub reason: String,
}

/// One cell of a [`ChartDataPoint`] — React's closed
/// `string | number | null` union, untagged so the wire stays the bare
/// JSON value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ChartDataPointValue {
    Str(String),
    Number(f64),
    Null,
}

/// React `ChartDataPoint` — `[key: string]: string | number | null`: one
/// transformed row, keyed by column name (any column may key the row).
/// A newtype over `BTreeMap` with `#[serde(transparent)]`, so the wire
/// stays a plain JSON object. JS object key order is insertion order;
/// points are read by column key and never by object order, so the
/// sorted iteration is inert on the semantic while making construction
/// deterministic — see module docs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ChartDataPoint(pub BTreeMap<String, ChartDataPointValue>);

#[cfg(test)]
mod tests;
