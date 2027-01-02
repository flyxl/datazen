
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

wire_enum! {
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
    pub const ALL: [Self; 5] = [Self::Bar, Self::Line, Self::Pie, Self::Scatter, Self::Area];

    pub fn from_str(value: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|kind| kind.as_str() == value)
            .unwrap_or_default()
    }
}

impl Default for ChartType {
    fn default() -> Self {
        Self::Bar
    }
}

wire_enum! {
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
    fn default() -> Self {
        Self::None
    }
}

wire_enum! {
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
    fn default() -> Self {
        Self::None
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartField {
    pub name: String,
    pub data_type: String,
    pub inferred_type: InferredFieldType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distinct_count: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_values: Option<Vec<Value>>,
}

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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_domain: Option<(f64, f64)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_ticks: Option<Vec<f64>>,
}

impl ChartConfig {
    pub fn chart_type(mut self, chart_type: ChartType) -> Self {
        self.chart_type = chart_type;
        self
    }
}

impl Default for ChartConfig {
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartRecommendation {
    pub chart_type: ChartType,
    pub x_axis: Option<String>,
    pub y_axes: Vec<String>,
    pub group_by: Option<String>,
    pub aggregation: AggregationType,
    pub confidence: f64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ChartDataPointValue {
    Str(String),
    Number(f64),
    Null,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ChartDataPoint(pub BTreeMap<String, ChartDataPointValue>);

#[cfg(test)]
mod tests;
