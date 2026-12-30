//! Text and structured cell serialization shared by the clipboard and query exports.
use serde_json::{Map, Value};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardFormat {
    Tsv,
    Csv,
    Json,
    Plain,
    Html,
    Markdown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SerializeCellsOptions {
    pub format: ClipboardFormat,
    pub column_names: Vec<String>,
    pub include_header: Option<bool>,
    pub null_literal: String,
    pub json_objects: bool,
    pub json_indent: usize,
}

impl SerializeCellsOptions {
    pub fn new(format: ClipboardFormat, column_names: Vec<String>) -> Self {
        Self {
            format,
            column_names,
            include_header: None,
            null_literal: String::new(),
            json_objects: false,
            json_indent: 0,
        }
    }
}

fn cell_to_text(value: &Value, null_literal: &str) -> String {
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

fn table_width(rows: &[Vec<Value>], column_names: &[String]) -> usize {
    if !column_names.is_empty() {
        return column_names.len();
    }
    rows.iter().map(Vec::len).max().unwrap_or(0)
}

fn escape_delimited(text: &str, delimiter: &str) -> String {
    if text.contains(delimiter) || text.contains('"') || text.contains('\n') || text.contains('\r')
    {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

pub fn escape_html_cell_text(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub fn escape_markdown_cell_text_value(text: &str) -> String {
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
    format: ClipboardFormat,
    column_names: &[String],
    include_header: bool,
) -> String {
    serialize_clipboard_cells(
        rows,
        &SerializeCellsOptions {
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
    serialize_cells(rows, ClipboardFormat::Tsv, &[], false)
}

pub fn serialize_data_table_rows_as_csv(column_names: &[String], rows: &[Vec<Value>]) -> String {
    serialize_cells(rows, ClipboardFormat::Csv, column_names, true)
}

pub fn serialize_data_table_rows_as_json(column_names: &[String], rows: &[Vec<Value>]) -> String {
    serialize_cells(rows, ClipboardFormat::Json, column_names, false)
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
    serialize_cells(&column, ClipboardFormat::Tsv, &[String::new()], false)
}

pub fn escape_csv_field(value: &Value) -> String {
    escape_delimited(&cell_to_text(value, ""), ",")
}

pub fn escape_markdown_field(value: &Value) -> String {
    escape_markdown_cell_text_value(&cell_to_text(value, ""))
}

pub fn serialize_clipboard_cells(rows: &[Vec<Value>], options: &SerializeCellsOptions) -> String {
    let null_literal = options.null_literal.as_str();
    if options.format == ClipboardFormat::Json {
        fn json<T: serde::Serialize + ?Sized>(rows: &T, indent: usize) -> String {
            if indent == 0 {
                serde_json::to_string(rows)
            } else {
                serde_json::to_string_pretty(rows)
            }
            .unwrap_or_else(|_| "[]".to_owned())
        }
        if !options.json_objects {
            return json(rows, options.json_indent);
        }
        let records: Vec<_> = rows
            .iter()
            .map(|row| row_to_named_record(&options.column_names, row))
            .collect();
        return json(&records, options.json_indent);
    }

    let width = table_width(rows, &options.column_names);
    let cells_of = |row: &[Value]| -> Vec<String> {
        (0..width)
            .map(|index| cell_to_text(row.get(index).unwrap_or(&Value::Null), null_literal))
            .collect()
    };

    if options.format == ClipboardFormat::Plain {
        let mut lines = Vec::new();
        if options.include_header == Some(true) && !options.column_names.is_empty() {
            lines.push(options.column_names.join("\t"));
        }
        for row in rows {
            lines.push(cells_of(row).join("\t"));
        }
        return lines.join("\n");
    }

    if options.format == ClipboardFormat::Html {
        let mut lines = vec!["<table>".to_owned()];
        if !options.column_names.is_empty() {
            let head: String = options
                .column_names
                .iter()
                .map(|name| format!("<th>{}</th>", escape_html_cell_text(name)))
                .collect();
            lines.push(format!("<thead><tr>{head}</tr></thead>"));
        }
        if !rows.is_empty() {
            lines.push("<tbody>".to_owned());
            for row in rows {
                let cells: String = cells_of(row)
                    .iter()
                    .map(|cell| format!("<td>{}</td>", escape_html_cell_text(cell)))
                    .collect();
                lines.push(format!("<tr>{cells}</tr>"));
            }
            lines.push("</tbody>".to_owned());
        }
        lines.push("</table>".to_owned());
        return lines.join("\n");
    }

    if options.format == ClipboardFormat::Markdown {
        let head: Vec<String> = if options.column_names.is_empty() {
            vec![String::new(); width]
        } else {
            options.column_names.clone()
        };
        let head_cells: Vec<String> = head
            .iter()
            .map(|name| escape_markdown_cell_text_value(name))
            .collect();
        let separator: Vec<&str> = head.iter().map(|_| "---").collect();
        let mut lines = vec![
            format!("| {} |", head_cells.join(" | ")),
            format!("| {} |", separator.join(" | ")),
        ];
        for row in rows {
            let cells: Vec<String> = cells_of(row)
                .iter()
                .map(|cell| escape_markdown_cell_text_value(cell))
                .collect();
            lines.push(format!("| {} |", cells.join(" | ")));
        }
        return lines.join("\n");
    }

    let delimiter = if options.format == ClipboardFormat::Csv {
        ","
    } else {
        "\t"
    };
    let include_header = options
        .include_header
        .unwrap_or(options.format == ClipboardFormat::Csv);
    let mut lines = Vec::new();
    if include_header {
        let header: Vec<String> = (0..width)
            .map(|index| {
                escape_delimited(
                    options.column_names.get(index).map_or("", String::as_str),
                    delimiter,
                )
            })
            .collect();
        lines.push(header.join(delimiter));
    }
    for row in rows {
        let cells: Vec<String> = cells_of(row)
            .iter()
            .map(|cell| escape_delimited(cell, delimiter))
            .collect();
        lines.push(cells.join(delimiter));
    }
    lines.join("\n")
}
