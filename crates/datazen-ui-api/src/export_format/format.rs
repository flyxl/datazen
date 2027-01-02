use serde::{Serialize, Serializer};
use serde_json::Value;

use super::filename::{format_extension, text_mime_type};
use super::types::*;
use crate::{serialize_cells, ExportDataFormat, SerializeFormat};

const BACKTICK_DIALECTS: &[&str] = &[
    "mysql",
    "mariadb",
    "doris",
    "starrocks",
    "manticore",
    "ob_oracle",
    "kiwi",
];

const NO_QUOTE_DIALECTS: &[&str] = &[
    "elasticsearch",
    "hbase",
    "influxdb",
    "mongodb",
    "redis",
    "vector",
    "victoriametrics",
];

const MYSQL_ESCAPE_DIALECTS: &[&str] = &[
    "mysql",
    "mariadb",
    "doris",
    "starrocks",
    "manticore",
    "ob_oracle",
];

fn cell_at(row: &[Value], index: usize) -> &Value {
    row.get(index).unwrap_or(&Value::Null)
}

pub fn sql_quote_char(database_type: Option<&str>) -> &'static str {
    match database_type {
        None => "\"",
        Some(db) if BACKTICK_DIALECTS.contains(&db) => "`",
        Some("sqlserver") => "[",
        Some(db) if NO_QUOTE_DIALECTS.contains(&db) => "",
        Some(_) => "\"",
    }
}

pub fn escape_sql_ident(name: &str, database_type: Option<&str>) -> String {
    match sql_quote_char(database_type) {
        "`" => format!("`{}`", name.replace('`', "``")),
        "\"" => format!("\"{}\"", name.replace('"', "\"\"")),
        "[" => format!("[{}]", name.replace(']', "]]")),
        _ => name.to_owned(),
    }
}

fn json_text(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| value.to_string())
}

fn quoted_literal(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

pub fn default_escape_sql_literal(value: &Value) -> String {
    match value {
        Value::Null => "NULL".to_owned(),
        Value::Number(number) => number.to_string(),
        Value::Bool(flag) => if *flag { "TRUE" } else { "FALSE" }.to_owned(),
        Value::String(text) => quoted_literal(text),
        Value::Array(_) | Value::Object(_) => quoted_literal(&json_text(value)),
    }
}

pub fn mysql_escape_sql_literal(value: &Value) -> String {
    let text = match value {
        Value::String(text) => text,
        Value::Array(_) | Value::Object(_) => &json_text(value),
        _ => return default_escape_sql_literal(value),
    };
    quoted_literal(&text.replace('\\', "\\\\").replace('"', "\\\""))
}

pub fn escape_sql_literal(value: &Value, database_type: Option<&str>) -> String {
    if database_type.is_some_and(|db| MYSQL_ESCAPE_DIALECTS.contains(&db)) {
        mysql_escape_sql_literal(value)
    } else {
        default_escape_sql_literal(value)
    }
}

fn sql_begin_transaction(database_type: Option<&str>) -> &'static str {
    if database_type == Some("sqlserver") {
        "BEGIN TRANSACTION;"
    } else {
        "BEGIN;"
    }
}

const SQL_COMMIT: &str = "COMMIT;";

fn format_sql_insert_header(
    table_name: &str,
    cols: &[String],
    database_type: Option<&str>,
) -> String {
    let col_list = cols
        .iter()
        .map(|col| escape_sql_ident(col, database_type))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "INSERT INTO {} ({}) VALUES",
        escape_sql_ident(table_name, database_type),
        col_list
    )
}

fn format_sql_insert_tuple(row: &[Value], cols: &[String], database_type: Option<&str>) -> String {
    let values = cols
        .iter()
        .enumerate()
        .map(|(index, _)| escape_sql_literal(cell_at(row, index), database_type))
        .collect::<Vec<_>>()
        .join(", ");
    format!("({values})")
}

pub fn format_sql_insert_script(
    table_name: &str,
    cols: &[String],
    rows: &[Vec<Value>],
    database_type: Option<&str>,
    batch_size: usize,
) -> String {
    let mut lines = vec![sql_begin_transaction(database_type).to_owned()];
    if rows.is_empty() {
        lines.push(SQL_COMMIT.to_owned());
        return lines.join("\n");
    }
    let header = format_sql_insert_header(table_name, cols, database_type);
    let size = batch_size.max(1);
    for chunk in rows.chunks(size) {
        let tuples = chunk
            .iter()
            .map(|row| format!("  {}", format_sql_insert_tuple(row, cols, database_type)))
            .collect::<Vec<_>>()
            .join(",\n");
        lines.push(format!("{header}\n{tuples};"));
    }
    lines.push(SQL_COMMIT.to_owned());
    lines.join("\n")
}

struct JsonRows<'a>(&'a [String], &'a [Vec<Value>]);

impl Serialize for JsonRows<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(
            self.1
                .iter()
                .map(|row| ProjectedRecord(self.0, row)),
        )
    }
}

struct ProjectedRecord<'a>(&'a [String], &'a [Value]);

impl Serialize for ProjectedRecord<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let cells = self
            .0
            .iter()
            .enumerate()
            .map(|(i, name)| (name, cell_at(self.1, i)));
        serializer.collect_map(cells)
    }
}

fn escape_tsv_field(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.replace(['\t', '\n'], " ").replace('\r', ""),
        _ => value.to_string(),
    }
}

pub fn apply_csv_formula_guard(escaped: &str) -> String {
    if escaped.starts_with(|ch| matches!(ch, '=' | '+' | '-' | '@')) && !escaped.starts_with('"') {
        format!("\"{escaped}\"")
    } else {
        escaped.to_owned()
    }
}

fn delimited_rows(
    columns: &[String],
    rows: &[Vec<Value>],
    delimiter: &str,
    escape: fn(&Value) -> String,
) -> String {
    let mut output = columns
        .iter()
        .map(|name| escape(&Value::String(name.clone())))
        .collect::<Vec<_>>()
        .join(delimiter);
    for row in rows {
        output.push('\n');
        for index in 0..columns.len() {
            if index > 0 {
                output.push_str(delimiter);
            }
            output.push_str(&escape(cell_at(row, index)));
        }
    }
    output
}

pub fn csv_cell(value: &Value) -> String {
    apply_csv_formula_guard(&crate::escape_csv_field(value))
}

pub fn csv_rows(columns: &[String], rows: &[Vec<Value>]) -> String {
    delimited_rows(columns, rows, ",", csv_cell)
}

pub fn tsv_rows(columns: &[String], rows: &[Vec<Value>]) -> String {
    delimited_rows(columns, rows, "\t", escape_tsv_field)
}

pub fn render_export_text(
    table_name: &str,
    cols: &[String],
    rows: &[Vec<Value>],
    format: ExportDataFormat,
    database_type: Option<&str>,
) -> Result<TextExportResult<&'static str>, ExportFormatError> {
    if cols.is_empty() {
        return Err(ExportFormatError::NoColumns);
    }
    let content = match format {
        ExportDataFormat::Csv => csv_rows(cols, rows),
        ExportDataFormat::Tsv => tsv_rows(cols, rows),
        ExportDataFormat::Json => serde_json::to_string_pretty(&JsonRows(cols, rows))
            .map_err(|_| ExportFormatError::BinaryFormatNotText(format))?,
        ExportDataFormat::Markdown => serialize_cells(rows, SerializeFormat::Markdown, cols, false),
        ExportDataFormat::SqlInsert => {
            format_sql_insert_script(table_name, cols, rows, database_type, SQL_INSERT_BATCH_SIZE)
        }
        ExportDataFormat::SqlUpdate => {
            return Err(ExportFormatError::SqlUpdateRequiresVerifiedSource);
        }
        ExportDataFormat::Xlsx | ExportDataFormat::Parquet => {
            return Err(ExportFormatError::BinaryFormatNotText(format));
        }
    };
    Ok(TextExportResult {
        content,
        extension: format_extension(format),
        mime_type: text_mime_type(format).ok_or(ExportFormatError::BinaryFormatNotText(format))?,
    })
}
