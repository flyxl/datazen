use serde_json::{Map, Value};

pub use crate::grid_clipboard::ClipboardFormat as SerializeFormat;

pub(crate) fn cell_to_text(value: &Value, null_literal: &str) -> String {
    match value {
        Value::Null => null_literal.to_owned(),
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(flag) => flag.to_string(),
        Value::Array(_) | Value::Object(_) => {
            serde_json::to_string(value).unwrap_or_else(|_| value.to_string())
        }
    }
}

pub(crate) fn table_width(rows: &[Vec<Value>], column_names: &[String]) -> usize {
    if !column_names.is_empty() {
        return column_names.len();
    }
    rows.iter().map(Vec::len).max().unwrap_or(0)
}

pub(crate) fn escape_delimited(text: &str, delimiter: &str) -> String {
    if text.contains(delimiter) || text.contains('"') || text.contains('\n') || text.contains('\r')
    {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

pub(crate) fn escape_html_cell(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub(crate) fn escape_markdown_cell_text(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('|', "\\|")
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "<br>")
}

pub fn row_to_named_record(column_names: &[String], row: &[Value]) -> Map<String, Value> {
    let mut record = Map::new();
    for (index, name) in column_names.iter().enumerate() {
        if !name.is_empty() {
            record.insert(name.clone(), row.get(index).cloned().unwrap_or(Value::Null));
        }
    }
    record
}

pub fn serialize_cells(
    rows: &[Vec<Value>],
    format: SerializeFormat,
    column_names: &[String],
    include_header: bool,
) -> String {
    crate::serialize_clipboard_cells(
        rows,
        &crate::SerializeCellsOptions {
            format,
            column_names: column_names.to_vec(),
            include_header: Some(include_header),
            json_objects: true,
            json_indent: 2,
            null_literal: String::new(),
        },
    )
}

pub fn serialize_data_table_rows_as_tsv(rows: &[Vec<Value>]) -> String {
    serialize_cells(rows, SerializeFormat::Tsv, &[], false)
}

pub fn serialize_data_table_rows_as_csv(column_names: &[String], rows: &[Vec<Value>]) -> String {
    serialize_cells(rows, SerializeFormat::Csv, column_names, true)
}

pub fn serialize_data_table_rows_as_json(column_names: &[String], rows: &[Vec<Value>]) -> String {
    serialize_cells(rows, SerializeFormat::Json, column_names, false)
}

pub fn serialize_data_table_column_values(column_index: i64, rows: &[Vec<Value>]) -> String {
    if column_index < 0 {
        return String::new();
    }
    let index = column_index as usize;
    let column: Vec<Vec<Value>> = rows
        .iter()
        .map(|row| vec![row.get(index).cloned().unwrap_or(Value::Null)])
        .collect();
    serialize_cells(&column, SerializeFormat::Tsv, &[String::new()], false)
}
