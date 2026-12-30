//! Shared initial sizing for tables, query results and workflow steps.
//! Measure rendered UTF-16 units, matching the React grid.

use serde_json::Value;

/// The untyped fallback width (React `DEFAULT_COL_WIDTH`).
pub const DEFAULT_COL_WIDTH: f32 = 150.0;
/// The drag floor (React `MIN_COL_WIDTH`).
pub const MIN_COL_WIDTH: f32 = 60.0;
/// The measurement clamp (React `MAX_COL_WIDTH`).
pub const MAX_COL_WIDTH: f32 = 400.0;
/// Header char width estimate (React `HEADER_CHAR_PX`).
pub const HEADER_CHAR_PX: f32 = 6.5;
/// Data char width estimate (React `DATA_CHAR_PX`).
pub const DATA_CHAR_PX: f32 = 7.5;
/// Cell horizontal padding (React `CELL_PADDING`).
pub const CELL_PADDING: f32 = 24.0;
/// Header content gap (React `HEADER_CONTENT_GAP`).
pub const HEADER_CONTENT_GAP: f32 = 8.0;
/// How many rows the data sample measures (React `SAMPLE_ROWS`).
pub const SAMPLE_ROWS: usize = 20;
/// The always-present sort menu button's reservation.
pub const SORT_CONTROL_WIDTH: f32 = 24.0;

/// One column's inputs for the width heuristic (React
/// `{ name, type? }`).
#[derive(Clone, Copy, Debug)]
pub struct ColumnWidthInput<'a> {
    pub name: &'a str,
    pub data_type: Option<&'a str>,
}

impl<'a> ColumnWidthInput<'a> {
    pub fn new(name: &'a str, data_type: Option<&'a str>) -> Self {
        Self { name, data_type }
    }
}

/// Read a cell's display length without copying the row.
pub trait WidthSample {
    fn display_units(&self) -> usize;
}

impl WidthSample for String {
    fn display_units(&self) -> usize {
        self.encode_utf16().count()
    }
}

impl WidthSample for Value {
    fn display_units(&self) -> usize {
        match self {
            Value::Null => 0,
            Value::String(text) => text.display_units(),
            other => other.to_string().display_units(),
        }
    }
}

impl WidthSample for Option<Value> {
    fn display_units(&self) -> usize {
        self.as_ref().map_or(0, WidthSample::display_units)
    }
}

fn type_width(ty: &str) -> f32 {
    let ty = ty.to_ascii_lowercase();
    if ty.contains("bool") {
        80.0
    } else if ty.contains("serial")
        || ty.contains("bigint")
        || matches!(ty.as_str(), "integer" | "int4" | "int2" | "smallint")
    {
        90.0
    } else if ["numeric", "decimal", "float", "double", "real"]
        .iter()
        .any(|part| ty.contains(part))
    {
        100.0
    } else if ty.contains("timestamp") || ty.contains("date") {
        180.0
    } else if ty.contains("json") {
        260.0
    } else {
        DEFAULT_COL_WIDTH
    }
}

pub fn compute_initial_column_widths<T: WidthSample>(
    columns: &[ColumnWidthInput<'_>],
    rows: &[Vec<T>],
) -> Vec<f32> {
    columns
        .iter()
        .enumerate()
        .map(|(index, column)| {
            let header = column.name.encode_utf16().count() as f32 * HEADER_CHAR_PX
                + CELL_PADDING
                + SORT_CONTROL_WIDTH
                + HEADER_CONTENT_GAP;
            let units = rows
                .iter()
                .take(SAMPLE_ROWS)
                .filter_map(|row| row.get(index))
                .map(WidthSample::display_units)
                .max()
                .unwrap_or_default();
            let data = units as f32 * DATA_CHAR_PX + CELL_PADDING;
            type_width(column.data_type.unwrap_or_default())
                .max(header)
                .max(data)
                .clamp(MIN_COL_WIDTH, MAX_COL_WIDTH)
        })
        .collect()
}
