
use base64::{engine::general_purpose::STANDARD, Engine as _};
pub use datazen_ui_api::{csv_cell, XLSX_MIME_TYPE};
use datazen_ui_api::{
    format_extension, render_export_text, BatchExportDataFormat as ExportDataFormat,
    ExportFormatError as SharedExportError, TextExportLayout,
};
use rust_xlsxwriter::{Workbook, Worksheet, XlsxError};
use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProvidedColumn {
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportFormatError {
    NoColumns,
    SqlUpdateNeedsSetColumn,
    CannotFormatAsText { format: ExportDataFormat },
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

pub type TextExportResult = datazen_ui_api::TextExportResult<&'static str>;

pub type BinaryExportResult = datazen_ui_api::BinaryExportResult<&'static str>;

pub fn format_rows_as_text(
    table_name: &str,
    columns: &[ProvidedColumn],
    rows: &[Vec<Value>],
    format: ExportDataFormat,
    database_type: Option<&str>,
    primary_key: Option<&str>,
) -> Result<TextExportResult, ExportFormatError> {
    let cols = columns
        .iter()
        .map(|column| column.name.clone())
        .collect::<Vec<_>>();
    render_export_text(
        table_name,
        &cols,
        rows,
        format,
        database_type,
        primary_key,
        TextExportLayout::RetainedProjection,
    )
    .map_err(|error| match error {
        SharedExportError::NoColumns => ExportFormatError::NoColumns,
        SharedExportError::SqlUpdateNeedsNonKeyColumn => ExportFormatError::SqlUpdateNeedsSetColumn,
        _ => ExportFormatError::CannotFormatAsText { format },
    })
}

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
