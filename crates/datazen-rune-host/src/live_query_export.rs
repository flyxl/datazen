//! Save one complete, previously published native result. This path never executes SQL.
use datazen::shared::id::{ArtifactId, Counter};
use datazen_driver_api::resource::ResultChunk;
use datazen_ui_api::{
    apply_csv_formula_guard, serialize_cells, NativeQueryCsvSource, SerializeFormat,
};
use std::path::Path;

use super::RuntimeConnectionUseCases;

const UNAVAILABLE: &str = "The retained query result is no longer available.";
const TOO_LARGE: &str = "This retained query result is too large to save as CSV.";
const MAX_BYTES: u64 = 16 * 1024 * 1024;

pub(super) async fn save(
    runtime: &RuntimeConnectionUseCases,
    source: NativeQueryCsvSource,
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
    let context = crate::host_request_context();
    let artifact_id = ArtifactId::new(source.artifact_id);
    let first = runtime
        .read_artifact_chunk(context, artifact_id.clone(), Counter::ZERO)
        .await
        .map_err(|_| UNAVAILABLE)?;
    if !first.complete || first.published_chunk_count.get() == 0 {
        return Err(UNAVAILABLE.into());
    }
    if first.published_byte_length.get() > MAX_BYTES {
        return Err(TOO_LARGE.into());
    }
    let mut has_columns = false;
    let mut rows = Vec::new();
    for index in 0..first.published_chunk_count.get() {
        let chunk = if index == 0 {
            first.clone()
        } else {
            runtime
                .read_artifact_chunk(context, artifact_id.clone(), Counter::new(index))
                .await
                .map_err(|_| UNAVAILABLE)?
        };
        if !chunk.complete || chunk.source.execution_id.as_str() != source.execution_id {
            return Err(UNAVAILABLE.into());
        }
        if chunk.source.statement_index != source.statement_index {
            continue;
        }
        let Some(output) = chunk.output else {
            continue;
        };
        if output["kind"] == "statementMetadata" {
            let columns = output["columns"].as_array().ok_or(UNAVAILABLE)?;
            if columns.len() != source.columns.len()
                || !columns
                    .iter()
                    .zip(&source.columns)
                    .all(|(column, name)| column["name"].as_str() == Some(name.as_str()))
            {
                return Err(UNAVAILABLE.into());
            }
            has_columns = true;
        } else if let Ok(chunk) = serde_json::from_value::<ResultChunk>(output) {
            if chunk.statement_index != source.statement_index as usize {
                return Err(UNAVAILABLE.into());
            }
            for row in chunk.rows {
                if row.len() != source.columns.len() {
                    return Err(UNAVAILABLE.into());
                }
                rows.push(
                    row.into_iter()
                        .map(|cell| {
                            cell.map(serde_json::to_value)
                                .transpose()
                                .map(|cell| cell.unwrap_or_default())
                        })
                        .collect::<Result<Vec<_>, _>>()
                        .map_err(|_| UNAVAILABLE)?,
                );
                if rows.len() > source.row_count as usize {
                    return Err(UNAVAILABLE.into());
                }
            }
        }
    }
    if !has_columns || rows.len() != source.row_count as usize {
        return Err(UNAVAILABLE.into());
    }
    let report = retained_csv(&source.columns, rows);
    if report.len() as u64 > MAX_BYTES {
        return Err(TOO_LARGE.into());
    }
    crate::jobs::save_new_file(destination, &report)
        .map_err(|_| "Could not save the result. Choose a new writable .csv file.".into())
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
        || !destination.extension().and_then(|suffix| suffix.to_str())
            .is_some_and(|suffix| suffix.eq_ignore_ascii_case("csv"))
    {
        return Err("Choose a new .csv file.".into());
    }
    if columns.is_empty() || rows.is_empty()
        || rows.iter().any(|row| row.len() != columns.len())
    {
        return Err("The loaded workflow rows are no longer available.".into());
    }

    // Bound serialization without allocating a second JSON copy. Input and
    // encoded CSV limits are independent: quoting/escaping can grow the CSV.
    struct Budget(u64);
    impl std::io::Write for Budget {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 = self.0.checked_sub(bytes.len() as u64)
                .ok_or_else(|| std::io::Error::other("workflow CSV input limit"))?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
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
