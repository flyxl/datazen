//! Typed captured data remains owned by its single tile/history slot.
use super::super::{query_result_chart, retained_table};
use crate::components::chart::{
    chart_empty_state::{ChartEmptyReason, ChartEmptyState},
    chart_view::{ColumnInfo, StatementCell, StatementResult, MAX_CHART_ROWS},
};
use crate::ui::prelude::*;
use datazen_ui_api::{
    native_dashboard_integer_table::{IntegerTable, Outcome, ReportScalar, ScalarTable},
    ChartConfig,
};

pub(super) enum Capture {
    Integer(IntegerTable),
    Scalar(ScalarTable),
}

impl Capture {
    pub(super) fn from_detail(reply: Outcome) -> Option<Self> {
        fn shape<Cell>(columns: &[String], rows: &[Vec<Cell>]) -> bool {
            !columns.is_empty() && rows.iter().all(|row| row.len() == columns.len())
        }
        match reply {
            Outcome::Detail(table) if shape(&table.columns, &table.rows) => {
                Some(Self::Integer(table))
            }
            Outcome::ScalarDetail(table)
                if shape(&table.columns, &table.rows)
                    && table.rows.iter().flatten().all(
                        |cell| !matches!(cell, ReportScalar::Real(value) if !value.is_finite()),
                    ) =>
            {
                Some(Self::Scalar(table))
            }
            _ => None,
        }
    }

    pub(super) fn table(&self, k: &Kit) -> El {
        match self {
            Self::Integer(value) => retained_table::stock_table(
                &value.columns,
                "INTEGER",
                &value.rows,
                |n: &Option<i64>| n.map_or_else(|| "NULL".to_owned(), |n| n.to_string()),
                k,
            ),
            Self::Scalar(value) => {
                retained_table::stock_table(&value.columns, "", &value.rows, scalar_glyph, k)
            }
        }
    }

    pub(super) fn chart(&self, config: Option<&ChartConfig>, dark: bool) -> El {
        let empty = |reason| {
            layout::full_column("dashboard-stock-scalar-chart")
                .h(270.0)
                .child(ChartEmptyState::new(reason).build(dark))
        };
        let Some(config) = config else {
            return empty(ChartEmptyReason::NoConfig);
        };
        let (columns, empty_rows) = match self {
            Self::Integer(table) => (&table.columns, table.rows.is_empty()),
            Self::Scalar(table) => (&table.columns, table.rows.is_empty()),
        };
        let unique = |name: &str| {
            columns
                .iter()
                .filter(|column| column.as_str() == name)
                .count()
                == 1
        };
        if !config.x_axis.as_deref().is_some_and(unique)
            || config.y_axes.is_empty()
            || !config.y_axes.iter().all(|axis| unique(axis))
            || config.group_by.as_deref().is_some_and(|axis| !unique(axis))
        {
            return empty(ChartEmptyReason::NoConfig);
        }
        if empty_rows {
            return empty(ChartEmptyReason::NoData);
        }
        // Only the chart's display projection needs floating point.
        let rows = match self {
            Self::Integer(table) => plot_rows(&table.rows, |n| {
                n.map_or(StatementCell::Null, |n| StatementCell::Number(n as f64))
            }),
            Self::Scalar(table) => plot_rows(&table.rows, |value| match value {
                ReportScalar::Null => StatementCell::Null,
                ReportScalar::Integer(n) => StatementCell::Number(*n as f64),
                ReportScalar::Real(n) => StatementCell::Number(*n),
                ReportScalar::Text(text) => StatementCell::Text(text.clone()),
            }),
        };
        let result = StatementResult {
            columns: columns
                .iter()
                .map(|name| ColumnInfo {
                    name: name.clone(),
                    data_type: String::new(),
                })
                .collect(),
            rows,
        };
        query_result_chart::mount_stock_scalar(&result, config, dark)
    }
}

fn plot_rows<Cell>(
    rows: &[Vec<Cell>],
    cell: fn(&Cell) -> StatementCell,
) -> Vec<Vec<StatementCell>> {
    rows.iter()
        .take(MAX_CHART_ROWS)
        .map(|row| row.iter().map(cell).collect())
        .collect()
}

fn scalar_glyph(value: &ReportScalar) -> String {
    match value {
        ReportScalar::Null => "NULL".to_owned(),
        ReportScalar::Integer(n) => n.to_string(),
        ReportScalar::Real(n) => {
            serde_json::Number::from_f64(*n).map_or_else(|| "NULL".to_owned(), |n| n.to_string())
        }
        ReportScalar::Text(text) => text.clone(),
    }
}

#[cfg(test)]
mod capture_tests;
