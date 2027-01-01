use std::collections::BTreeMap;

use serde::{Serialize, Serializer};
use serde_json::{Map, Value};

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

fn require_columns(columns: &[ExportColumn]) -> Result<Vec<String>, ExportFormatError> {
    if columns.is_empty() {
        return Err(ExportFormatError::NoColumns);
    }
    Ok(columns.iter().map(|column| column.name.clone()).collect())
}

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

pub fn update_key_column(
    cols: &[String],
    columns: &[ExportColumn],
    primary_key: Option<&str>,
) -> Option<String> {
    borrowed_update_key(cols, columns, primary_key).map(str::to_owned)
}

fn borrowed_update_key<'a>(
    cols: &'a [String],
    columns: &'a [ExportColumn],
    primary_key: Option<&str>,
) -> Option<&'a str> {
    let explicit = primary_key.and_then(|key| cols.iter().find(|col| *col == key));
    let flagged = || {
        columns
            .iter()
            .find_map(|col| col.is_primary_key.then_some(&col.name))
    };
    explicit
        .or_else(flagged)
        .or_else(|| cols.first())
        .map(String::as_str)
}

pub fn format_sql_update_script(
    table_name: &str,
    columns: &[ExportColumn],
    rows: &[Vec<Value>],
    database_type: Option<&str>,
    primary_key: Option<&str>,
) -> Result<String, ExportFormatError> {
    let cols = require_columns(columns)?;
    let key = borrowed_update_key(&cols, columns, primary_key);
    render_sql_update(table_name, &cols, rows, database_type, key)
}

fn render_sql_update(
    table_name: &str,
    cols: &[String],
    rows: &[Vec<Value>],
    database_type: Option<&str>,
    primary_key: Option<&str>,
) -> Result<String, ExportFormatError> {
    let pk_index = primary_key
        .and_then(|key| cols.iter().position(|col| col == key))
        .unwrap_or(0);
    if cols.len() < 2 {
        return Err(ExportFormatError::SqlUpdateNeedsNonKeyColumn);
    }
    let table = escape_sql_ident(table_name, database_type);
    let identifiers: Vec<_> = cols
        .iter()
        .map(|col| escape_sql_ident(col, database_type))
        .collect();
    let mut script = format!("{}\n", sql_begin_transaction(database_type));
    for row in rows {
        let set = identifiers
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != pk_index)
            .map(|(i, ident)| {
                format!(
                    "{ident} = {}",
                    escape_sql_literal(cell_at(row, i), database_type)
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        let key = escape_sql_literal(cell_at(row, pk_index), database_type);
        script.push_str(&format!(
            "UPDATE {table} SET {set} WHERE {} = {key};\n",
            identifiers[pk_index]
        ));
    }
    script.push_str(SQL_COMMIT);
    Ok(script)
}

struct JsonRows<'a>(&'a [String], &'a [Vec<Value>], TextExportLayout);

impl Serialize for JsonRows<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(
            self.1
                .iter()
                .map(|row| ProjectedRecord(self.0, row, self.2)),
        )
    }
}

struct ProjectedRecord<'a>(&'a [String], &'a [Value], TextExportLayout);

impl Serialize for ProjectedRecord<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let cells = self
            .0
            .iter()
            .enumerate()
            .map(|(i, name)| (name, cell_at(self.1, i)));
        match self.2 {
            TextExportLayout::Options => cells
                .map(|(name, cell)| (name.clone(), cell.clone()))
                .collect::<Map<_, _>>()
                .serialize(serializer),
            // Retained rows preserve projection order and may repeat aliases.
            TextExportLayout::RetainedProjection => serializer.collect_map(cells),
        }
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

/// Preserve the two existing output contracts while sharing the encoders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextExportLayout {
    /// Historical map-shaped JSON and header terminator for an empty body.
    Options,
    /// Preserve projection order and repeated aliases in positional rows.
    RetainedProjection,
}

pub fn render_export_text(
    table_name: &str,
    cols: &[String],
    rows: &[Vec<Value>],
    format: ExportDataFormat,
    database_type: Option<&str>,
    primary_key: Option<&str>,
    layout: TextExportLayout,
) -> Result<TextExportResult<&'static str>, ExportFormatError> {
    if cols.is_empty() {
        return Err(ExportFormatError::NoColumns);
    }
    let content = match format {
        ExportDataFormat::Csv | ExportDataFormat::Tsv => {
            let mut output = if format == ExportDataFormat::Csv {
                csv_rows(cols, rows)
            } else {
                tsv_rows(cols, rows)
            };
            // The options-based API separates the header from an empty body.
            // Native saved pages end at the header when no rows were retained.
            if rows.is_empty() && layout == TextExportLayout::Options {
                output.push('\n');
            }
            output
        }
        ExportDataFormat::Json => serde_json::to_string_pretty(&JsonRows(cols, rows, layout))
            .or_else(|_| match layout {
                TextExportLayout::Options => Ok("[]".to_owned()),
                TextExportLayout::RetainedProjection => {
                    Err(ExportFormatError::BinaryFormatNotText(format))
                }
            })?,
        ExportDataFormat::Markdown => serialize_cells(rows, SerializeFormat::Markdown, cols, false),
        ExportDataFormat::SqlInsert => {
            format_sql_insert_script(table_name, cols, rows, database_type, SQL_INSERT_BATCH_SIZE)
        }
        ExportDataFormat::SqlUpdate => {
            render_sql_update(table_name, cols, rows, database_type, primary_key)?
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

pub fn format_rows_as_text(
    options: &FormatRowsOptions,
    format: ExportDataFormat,
) -> Result<TextExportResult, ExportFormatError> {
    let cols = require_columns(&options.columns)?;
    let primary_key = (format == ExportDataFormat::SqlUpdate)
        .then(|| borrowed_update_key(&cols, &options.columns, options.primary_key.as_deref()))
        .flatten();
    let result = render_export_text(
        &options.table_name,
        &cols,
        &options.rows,
        format,
        options.database_type.as_deref(),
        primary_key,
        TextExportLayout::Options,
    )?;
    Ok(TextExportResult {
        content: result.content,
        extension: result.extension.to_owned(),
        mime_type: result.mime_type.to_owned(),
    })
}

pub fn to_xlsx_cell(value: &Value) -> XlsxCellValue {
    match value {
        Value::Null => XlsxCellValue::Blank,
        Value::Bool(flag) => XlsxCellValue::Bool(*flag),
        Value::Number(number) => XlsxCellValue::Number(number.to_string()),
        Value::String(text) => XlsxCellValue::Text(text.clone()),
        Value::Array(_) | Value::Object(_) => XlsxCellValue::ObjectJson(json_text(value)),
    }
}

pub fn bytes_to_xlsx_cell(bytes: &[u8]) -> XlsxCellValue {
    XlsxCellValue::BytesHex(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub fn xlsx_sheet_rows(
    options: &FormatRowsOptions,
) -> Result<Vec<BTreeMap<String, XlsxCellValue>>, ExportFormatError> {
    let cols = require_columns(&options.columns)?;
    Ok(options
        .rows
        .iter()
        .map(|row| {
            let mut record = BTreeMap::new();
            for (index, col) in cols.iter().enumerate() {
                record.insert(col.clone(), to_xlsx_cell(cell_at(row, index)));
            }
            record
        })
        .collect())
}

pub fn format_rows_as_xlsx(
    options: &FormatRowsOptions,
    format: Option<ExportDataFormat>,
) -> Result<BinaryExportResult, ExportFormatError> {
    if let Some(format) = format {
        if format != ExportDataFormat::Xlsx {
            return Err(ExportFormatError::XlsxFormatRejected(format));
        }
    }
    let _ = xlsx_sheet_rows(options)?;
    Err(ExportFormatError::XlsxWriterUnavailable)
}
