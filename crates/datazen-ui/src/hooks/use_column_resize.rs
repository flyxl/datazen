
use serde_json::Value;

pub const DEFAULT_COL_WIDTH: f32 = 150.0;
pub const MIN_COL_WIDTH: f32 = 60.0;
pub const MAX_COL_WIDTH: f32 = 400.0;
pub const HEADER_CHAR_PX: f32 = 6.5;
pub const DATA_CHAR_PX: f32 = 7.5;
pub const CELL_PADDING: f32 = 24.0;
pub const HEADER_CONTENT_GAP: f32 = 8.0;
pub const SAMPLE_ROWS: usize = 20;
pub const SORT_CONTROL_WIDTH: f32 = 24.0;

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
