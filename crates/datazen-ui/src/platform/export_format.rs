//! Format retained rows for file export. The shared API owns the SQL
//! renderers, extension names and MIME types. Native saves use workbook
//! bytes directly. The base64 variant encodes the same workbook.

use base64::{engine::general_purpose::STANDARD, Engine as _};
pub use datazen_ui_api::{csv_cell, XLSX_MIME_TYPE};
use datazen_ui_api::{
    csv_rows, format_extension, format_sql_insert_script, format_sql_update_script,
    serialize_cells, text_mime_type, tsv_rows, BatchExportDataFormat as ExportDataFormat,
    ExportColumn, SerializeFormat, SQL_INSERT_BATCH_SIZE,
};
use rust_xlsxwriter::{Workbook, Worksheet, XlsxError};
use serde::{Serialize, Serializer};
use serde_json::Value;

/// Column name from a retained table page or query result.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProvidedColumn {
    pub name: String,
}

/// Cell value at a positional index; a short row reads as `null`, extras
/// are ignored (`cellAt` in `exportFormat.ts`).
fn cell_at<'a>(row: &'a [Value], index: usize) -> &'a Value {
    row.get(index).unwrap_or(&Value::Null)
}

/// Column names, or the `requireColumns` refusal
/// (`'export needs at least one column'`).
fn require_columns(columns: &[ProvidedColumn]) -> Result<Vec<String>, ExportFormatError> {
    if columns.is_empty() {
        return Err(ExportFormatError::NoColumns);
    }
    Ok(columns.iter().map(|column| column.name.clone()).collect())
}

/// Why the provided-rows formatter refused or failed. Every message is
/// the TS `Error` message verbatim, except `XlsxFailed`, which carries
/// the `rust_xlsxwriter` failure (there is no React counterpart — SheetJS
/// throws its own errors, and the kernel maps the same two limits to
/// actionable text, which this mirror copies).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportFormatError {
    /// `formatRowsAsText` / `formatRowsAsXlsx` with no columns
    /// (`'export needs at least one column'`).
    NoColumns,
    /// `sql_update` with a single-column table: every column is the key,
    /// so there is nothing to SET (`'sql_update export needs at least
    /// one non-key column to SET'`).
    SqlUpdateNeedsSetColumn,
    /// `formatRowsAsText` asked for a binary format
    /// (`"formatRowsAsText cannot format 'xlsx' as text"`).
    CannotFormatAsText { format: ExportDataFormat },
    /// The `rust_xlsxwriter` workbook build failed.
    XlsxFailed(String),
}

impl std::fmt::Display for ExportFormatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExportFormatError::NoColumns => f.write_str("export needs at least one column"),
            ExportFormatError::SqlUpdateNeedsSetColumn => {
                f.write_str("sql_update export needs at least one non-key column to SET")
            }
            ExportFormatError::CannotFormatAsText { format } => {
                write!(f, "formatRowsAsText cannot format '{format}' as text")
            }
            ExportFormatError::XlsxFailed(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for ExportFormatError {}

/// Map a `rust_xlsxwriter` failure onto the export error envelope,
/// turning the two limits users can hit into actionable validation
/// messages instead of library-internal text — the same mapping the
/// Rust export kernel applies (`crates/datazen/src/export/binary.rs`).
fn xlsx_error(err: XlsxError) -> ExportFormatError {
    match err {
        XlsxError::MaxStringLengthExceeded => ExportFormatError::XlsxFailed(
            "a cell exceeds Excel's 32767-character limit; shorten the value or export as CSV"
                .to_owned(),
        ),
        XlsxError::RowColumnLimitError => ExportFormatError::XlsxFailed(
            "export exceeds Excel's worksheet limits (1048576 rows / 16384 columns)".to_owned(),
        ),
        other => ExportFormatError::XlsxFailed(format!("XLSX write failed: {other}")),
    }
}

/// Text result — `TextExportResult` in `exportFormat.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextExportResult {
    pub content: String,
    pub extension: &'static str,
    pub mime_type: &'static str,
}

/// Binary result — `BinaryExportResult` in `exportFormat.ts`: the
/// workbook as base64, so the caller can decode it without touching the
/// backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BinaryExportResult {
    pub data_base64: String,
    pub extension: &'static str,
    pub mime_type: &'static str,
}

/// Emit entries in projection order. Building a JSON object first would
/// collapse repeated aliases and can reorder non-alphabetical columns.
struct Record<'a> {
    columns: &'a [String],
    row: &'a [Value],
}

impl Serialize for Record<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(
            self.columns
                .iter()
                .enumerate()
                .map(|(i, name)| (name, cell_at(self.row, i))),
        )
    }
}

/// Format already-loaded rows as text. Row values are the `Value`
/// positional shape over `columns`; a missing cell reads as `null`, an
/// over-long row's extras are ignored (`formatRowsAsText` in
/// `exportFormat.ts`).
pub fn format_rows_as_text(
    table_name: &str,
    columns: &[ProvidedColumn],
    rows: &[Vec<Value>],
    format: ExportDataFormat,
    database_type: Option<&str>,
    primary_key: Option<&str>,
) -> Result<TextExportResult, ExportFormatError> {
    // Unreachable through the type in React (`ExportTextFormat` has
    // neither `'xlsx'` nor `'parquet'`), but a caller that smuggles one
    // in must fail loudly, not silently return the wrong shape — so
    // both matches below return the refusal for those arms instead of
    // claiming they cannot happen.
    let cols = require_columns(columns)?;
    let extension = format_extension(format);
    let mime_type =
        text_mime_type(format).ok_or(ExportFormatError::CannotFormatAsText { format })?;
    let content = match format {
        ExportDataFormat::Csv => csv_rows(&cols, rows),
        ExportDataFormat::Tsv => tsv_rows(&cols, rows),
        ExportDataFormat::Json => {
            let records: Vec<_> = rows
                .iter()
                .map(|row| Record {
                    columns: &cols,
                    row,
                })
                .collect();
            serde_json::to_string_pretty(&records)
                .map_err(|_| ExportFormatError::CannotFormatAsText { format })?
        }
        ExportDataFormat::Markdown => {
            serialize_cells(rows, SerializeFormat::Markdown, &cols, false)
        }
        ExportDataFormat::SqlInsert => format_sql_insert_script(
            table_name,
            &cols,
            rows,
            database_type,
            SQL_INSERT_BATCH_SIZE,
        ),
        ExportDataFormat::SqlUpdate => {
            // Loaded rows carry names only. The explicit key supplied by the
            // caller wins, falling back to the first column.
            let named: Vec<_> = cols
                .into_iter()
                .map(|name| ExportColumn {
                    name,
                    is_primary_key: false,
                })
                .collect();
            format_sql_update_script(table_name, &named, rows, database_type, primary_key)
                .map_err(|_| ExportFormatError::SqlUpdateNeedsSetColumn)?
        }
        ExportDataFormat::Xlsx | ExportDataFormat::Parquet => {
            return Err(ExportFormatError::CannotFormatAsText { format });
        }
    };
    Ok(TextExportResult {
        content,
        extension,
        mime_type,
    })
}

/// Serialize each selected page or retained query with the same binary and
/// text encoders. The caller decides which formats its scope allows.
pub fn format_rows_as_bytes(
    table_name: &str,
    columns: &[ProvidedColumn],
    rows: &[Vec<Value>],
    format: ExportDataFormat,
    database_type: Option<&str>,
    primary_key: Option<&str>,
) -> Result<Vec<u8>, ExportFormatError> {
    if format == ExportDataFormat::Xlsx {
        return format_rows_as_xlsx_bytes(columns, rows);
    }
    format_rows_as_text(
        table_name,
        columns,
        rows,
        format,
        database_type,
        primary_key,
    )
    .map(|report| report.content.into_bytes())
}

/// One XLSX cell (`toXlsxCell` in `exportFormat.ts`): numbers / booleans
/// / strings pass through, `null` stays a blank cell, objects become
/// their JSON text (as the Rust writer does). Bytes and dates have no
/// wire form here (see the module docs): a JSON array renders as JSON
/// text, a timestamp as a string cell.
fn write_xlsx_cell(
    worksheet: &mut Worksheet,
    row: u32,
    col: u16,
    value: &Value,
) -> Result<(), ExportFormatError> {
    let written = match value {
        Value::Null => return Ok(()),
        Value::Bool(flag) => worksheet.write_boolean(row, col, *flag),
        Value::Number(number) => match number.as_f64() {
            Some(n) => worksheet.write_number(row, col, n),
            None => worksheet.write_string(row, col, number.to_string()),
        },
        Value::String(text) => worksheet.write_string(row, col, text),
        Value::Array(_) | Value::Object(_) => worksheet.write_string(row, col, value.to_string()),
    };
    written.map(|_| ()).map_err(xlsx_error)
}

/// A workbook for the native save path, with no base64 round trip.
pub fn format_rows_as_xlsx_bytes(
    columns: &[ProvidedColumn],
    rows: &[Vec<Value>],
) -> Result<Vec<u8>, ExportFormatError> {
    if columns.is_empty() {
        return Err(ExportFormatError::NoColumns);
    }
    let limit = |_| xlsx_error(XlsxError::RowColumnLimitError);
    let mut workbook = Workbook::new();
    let worksheet = workbook.add_worksheet();
    worksheet.set_name("Sheet1").map_err(xlsx_error)?;
    for (i, column) in columns.iter().enumerate() {
        let index = u16::try_from(i).map_err(limit)?;
        worksheet
            .write_string(0, index, &column.name)
            .map_err(xlsx_error)?;
    }
    for (i, row) in rows.iter().enumerate() {
        let index = u32::try_from(i + 1).map_err(limit)?;
        for (col, cell) in (0_u16..).zip(row.iter().take(columns.len())) {
            write_xlsx_cell(worksheet, index, col, cell)?;
        }
    }
    workbook.save_to_buffer().map_err(xlsx_error)
}

/// Encode the same XLSX bytes for text-only callers.
pub fn format_rows_as_xlsx(
    columns: &[ProvidedColumn],
    rows: &[Vec<Value>],
) -> Result<BinaryExportResult, ExportFormatError> {
    let bytes = format_rows_as_xlsx_bytes(columns, rows)?;
    Ok(BinaryExportResult {
        data_base64: STANDARD.encode(&bytes),
        extension: format_extension(ExportDataFormat::Xlsx),
        mime_type: XLSX_MIME_TYPE,
    })
}
