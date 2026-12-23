//! Save one complete, previously published native result. This path never executes SQL.
use base64::Engine as _;
use datazen::shared::id::{ArtifactId, Counter};
use datazen_driver_api::resource::ResultChunk;
use datazen_ui::platform::export_format::{format_rows_as_text, format_rows_as_xlsx};
use datazen_ui::platform::export_plan::{ExportDataFormat, ProvidedColumn};
use datazen_ui_api::native_batch_export::DataFormat;
use datazen_ui_api::{
    apply_csv_formula_guard, serialize_cells, NativeQueryExportRequest, SerializeFormat,
};
use std::path::Path;

use super::RuntimeConnectionUseCases;

const UNAVAILABLE: &str = "The retained query result is no longer available.";
const TOO_LARGE: &str = "This retained query result is too large to export.";
const MAX_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RetainedTableError {
    Missing,
    Denied,
    Invalid,
    TooLarge,
}

impl RetainedTableError {
    fn read(error: datazen::shared::error::ApiError) -> Self {
        use datazen::shared::error::ApiErrorCode;
        match error.code {
            ApiErrorCode::NotFound => Self::Missing,
            ApiErrorCode::PermissionDenied => Self::Denied,
            _ => Self::Invalid,
        }
    }

    fn export_message(self) -> &'static str {
        match self {
            Self::TooLarge => TOO_LARGE,
            _ => UNAVAILABLE,
        }
    }
}

pub(super) async fn save(
    runtime: &RuntimeConnectionUseCases,
    request: NativeQueryExportRequest,
    committed: &[datazen_ui_api::NativeQueryEdit],
    destination: &Path,
) -> Result<(), String> {
    let NativeQueryExportRequest {
        source,
        format,
        columns,
        rows: selected_rows,
        database_type,
    } = request;
    let extension = format.file_extension();
    if !destination.is_absolute()
        || !destination
            .extension()
            .and_then(|suffix| suffix.to_str())
            .is_some_and(|suffix| suffix.eq_ignore_ascii_case(extension))
    {
        return Err(format!("Choose a new .{extension} file."));
    }
    if matches!(format, DataFormat::Parquet | DataFormat::SqlUpdate) {
        return Err("This format is unavailable for a retained query result.".into());
    }
    if !valid_indexes(&columns, source.columns.len())
        || selected_rows
            .as_ref()
            .is_some_and(|rows| !valid_indexes(rows, source.row_count as usize))
    {
        return Err(UNAVAILABLE.into());
    }
    let mut rows = retained_table(runtime, &source, source.row_count as usize)
        .await
        .map_err(RetainedTableError::export_message)?
        .rows;
    for edit in committed {
        let Some(column) = source.columns.iter().position(|name| name == &edit.column) else {
            return Err(UNAVAILABLE.into());
        };
        let cell = rows
            .get_mut(edit.row)
            .and_then(|row| row.get_mut(column))
            .ok_or(UNAVAILABLE)?;
        cell.clone_from(&edit.value);
    }
    let columns_to_write: Vec<_> = columns
        .iter()
        .map(|&index| source.columns[index].clone())
        .collect();
    let rows = rows
        .into_iter()
        .enumerate()
        .filter(|(index, _)| {
            selected_rows
                .as_ref()
                .is_none_or(|rows| rows.binary_search(index).is_ok())
        })
        .map(|(_, row)| {
            row.into_iter()
                .enumerate()
                .filter_map(|(index, cell)| columns.binary_search(&index).is_ok().then_some(cell))
                .collect()
        })
        .collect();
    let report = format_result(format, columns_to_write, rows, database_type.as_deref())?;
    if report.len() as u64 > MAX_BYTES {
        return Err(TOO_LARGE.into());
    }
    crate::jobs::save_new_bytes(destination, &report)
        .map_err(|_| format!("Could not save the result. Choose a new writable .{extension} file."))
}

/// Read the exact original artifact with its ordinal columns. Readback uses
/// the same ownership, integrity and size gates as the regular export.
pub(super) async fn retained_table(
    runtime: &RuntimeConnectionUseCases,
    source: &datazen_ui_api::NativeQueryArtifact,
    max_rows: usize,
) -> Result<datazen_ui_api::dashboard_types::NativeWorkflowDashboardTable, RetainedTableError> {
    use datazen_ui_api::dashboard_types::{
        NativeWorkflowDashboardColumn, NativeWorkflowDashboardTable,
    };

    let context = crate::host_request_context();
    let artifact_id = ArtifactId::new(&source.artifact_id);
    let first = runtime
        .read_artifact_chunk(context, artifact_id.clone(), Counter::ZERO)
        .await
        .map_err(RetainedTableError::read)?;
    if !first.complete || first.published_chunk_count.get() == 0 {
        return Err(RetainedTableError::Invalid);
    }
    if first.published_byte_length.get() > MAX_BYTES {
        return Err(RetainedTableError::TooLarge);
    }
    let mut columns = None;
    let mut rows = Vec::new();
    let mut row_count = 0;
    let mut observed_rows = false;
    for index in 0..first.published_chunk_count.get() {
        let chunk = if index == 0 {
            first.clone()
        } else {
            runtime
                .read_artifact_chunk(context, artifact_id.clone(), Counter::new(index))
                .await
                .map_err(RetainedTableError::read)?
        };
        if !chunk.complete || chunk.source.execution_id.as_str() != source.execution_id {
            return Err(RetainedTableError::Invalid);
        }
        if chunk.source.statement_index != source.statement_index {
            continue;
        }
        let Some(output) = chunk.output else {
            continue;
        };
        if output["kind"] == "statementMetadata" {
            let header = output["columns"]
                .as_array()
                .ok_or(RetainedTableError::Invalid)?;
            if header.len() != source.columns.len()
                || !header
                    .iter()
                    .zip(&source.columns)
                    .all(|(column, name)| column["name"].as_str() == Some(name.as_str()))
            {
                return Err(RetainedTableError::Invalid);
            }
            columns = Some(
                header
                    .iter()
                    .zip(&source.columns)
                    .map(|(field, name)| NativeWorkflowDashboardColumn {
                        name: name.clone(),
                        data_type: field["dataType"].as_str().unwrap_or_default().to_owned(),
                        nullable: field["nullable"].as_bool().unwrap_or(true),
                    })
                    .collect(),
            );
        } else if let Ok(chunk) = serde_json::from_value::<ResultChunk>(output) {
            if chunk.statement_index != source.statement_index as usize {
                return Err(RetainedTableError::Invalid);
            }
            observed_rows = true;
            for row in chunk.rows {
                if row.len() != source.columns.len() {
                    return Err(RetainedTableError::Invalid);
                }
                row_count += 1;
                if row_count > source.row_count as usize {
                    return Err(RetainedTableError::Invalid);
                }
                if rows.len() == max_rows {
                    continue;
                }
                rows.push(
                    row.into_iter()
                        .map(|cell| {
                            cell.map(serde_json::to_value)
                                .transpose()
                                .map(|cell| cell.unwrap_or_default())
                        })
                        .collect::<Result<Vec<_>, _>>()
                        .map_err(|_| RetainedTableError::Invalid)?,
                );
            }
        }
    }
    if row_count != source.row_count as usize {
        return Err(RetainedTableError::Invalid);
    }
    let columns = match columns {
        Some(columns) => columns,
        // A completed SQLite SELECT can publish a row batch with no rows
        // and no column metadata. Accept only that exact observed empty
        // result; an absent/mismatched batch must still fail closed.
        None if source.row_count == 0 && source.columns.is_empty() && observed_rows => Vec::new(),
        None => return Err(RetainedTableError::Invalid),
    };
    Ok(NativeWorkflowDashboardTable {
        columns,
        rows,
        truncated: row_count > max_rows,
    })
}

fn valid_indexes(indexes: &[usize], len: usize) -> bool {
    indexes.last().is_some_and(|&index| index < len)
        && indexes.windows(2).all(|pair| pair[0] < pair[1])
}

fn format_result(
    format: DataFormat,
    columns: Vec<String>,
    rows: Vec<Vec<serde_json::Value>>,
    database_type: Option<&str>,
) -> Result<Vec<u8>, String> {
    if format == DataFormat::Csv {
        return Ok(retained_csv(&columns, rows).into_bytes());
    }
    let columns: Vec<_> = columns
        .into_iter()
        .map(|name| ProvidedColumn { name })
        .collect();
    let error = |_| "Could not format the retained query result.".to_owned();
    let format = match format {
        DataFormat::Tsv => ExportDataFormat::Tsv,
        DataFormat::Json => ExportDataFormat::Json,
        DataFormat::Markdown => ExportDataFormat::Markdown,
        DataFormat::SqlInsert => ExportDataFormat::SqlInsert,
        DataFormat::Xlsx => {
            let report = format_rows_as_xlsx(&columns, &rows).map_err(error)?;
            return base64::engine::general_purpose::STANDARD
                .decode(report.data_base64)
                .map_err(|_| "Could not encode the retained query result.".into());
        }
        _ => return Err("This format is unavailable for a retained query result.".into()),
    };
    format_rows_as_text("query_result", &columns, &rows, format, database_type, None)
        .map(|report| report.content.into_bytes())
        .map_err(error)
}

// A Workflow export supplies an immutable snapshot of the retained statement,
// never a Query artifact or a live connection. Only a native save-picker
// callback whose Workflow owner still matches may submit this snapshot.
pub(super) fn save_workflow_rows(
    columns: &[String],
    rows: Vec<Vec<serde_json::Value>>,
    destination: &Path,
) -> Result<(), String> {
    if !destination.is_absolute()
        || !destination
            .extension()
            .and_then(|suffix| suffix.to_str())
            .is_some_and(|suffix| suffix.eq_ignore_ascii_case("csv"))
    {
        return Err("Choose a new .csv file.".into());
    }
    if columns.is_empty() || rows.is_empty() || rows.iter().any(|row| row.len() != columns.len()) {
        return Err("The loaded workflow rows are no longer available.".into());
    }

    // Bound serialization without allocating a second JSON copy. Input and
    // encoded CSV limits are independent: quoting/escaping can grow the CSV.
    struct Budget(u64);
    impl std::io::Write for Budget {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 = self
                .0
                .checked_sub(bytes.len() as u64)
                .ok_or_else(|| std::io::Error::other("workflow CSV input limit"))?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    serde_json::to_writer(Budget(MAX_BYTES), &(columns, &rows))
        .map_err(|_| "The loaded workflow rows are too large to save as CSV.")?;
    let body = retained_csv(columns, rows);
    if body.len() as u64 > MAX_BYTES {
        return Err("The loaded workflow rows are too large to save as CSV.".into());
    }
    crate::jobs::save_new_file(destination, &body)
        .map_err(|_| "Could not save the result. Choose a new writable .csv file.".into())
}

fn retained_csv(columns: &[String], rows: Vec<Vec<serde_json::Value>>) -> String {
    let mut result = String::new();
    let header = columns
        .iter()
        .cloned()
        .map(serde_json::Value::String)
        .collect();
    for row in std::iter::once(header).chain(rows) {
        for (index, cell) in row.into_iter().enumerate() {
            if index > 0 {
                result.push(',');
            }
            // CSV's physical representation preserves SQL NULL versus an empty
            // string. Most CSV readers return both as a zero-length field.
            match cell {
                serde_json::Value::Null => {}
                serde_json::Value::String(ref s) if s.is_empty() => result.push_str("\"\""),
                cell => result.push_str(&apply_csv_formula_guard(&serialize_cells(
                    &[vec![cell]],
                    SerializeFormat::Csv,
                    &[],
                    false,
                ))),
            }
        }
        result.push('\n');
    }
    result
}

#[cfg(test)]
mod workflow_rows_tests {
    use super::save_workflow_rows;
    use serde_json::json;

    #[test]
    fn loaded_workflow_csv_preserves_unicode_null_and_empty_without_clobbering() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("workflow_result.csv");
        let columns = ["名称".to_owned(), "null".to_owned(), "empty".to_owned()];
        let rows = vec![vec![json!("a,测"), json!(null), json!("")]];
        save_workflow_rows(&columns, rows.clone(), &file).unwrap();
        let original = "名称,null,empty\n\"a,测\",,\"\"\n";
        assert_eq!(std::fs::read_to_string(&file).unwrap(), original);
        assert!(save_workflow_rows(&columns, rows, &file).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), original);
        let rejected = root.path().join("wrong.csv");
        assert!(save_workflow_rows(&columns, vec![vec![json!("ragged")]], &rejected).is_err());
        assert!(!rejected.exists());
    }
}
