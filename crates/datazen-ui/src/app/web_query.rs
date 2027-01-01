//! Read the existing server query artifact wire without inventing metadata.
//! The transport passes raw bytes, not JavaScript-parsed row numbers.

use serde::Deserialize;
use serde_json::Value;

pub(super) const INVALID_RESULT: &str = "The server returned an invalid query result.";
const MISSING_COLUMNS: &str = "The server did not publish query column metadata.";
const CHANGED_COLUMNS: &str = "The server changed the query column metadata.";

// Existing legacy wire projection, not a second typed row DTO. The future
// typed encoding can replace this adapter without changing the grid contract.
#[derive(Debug, PartialEq, Eq, Deserialize)]
pub(super) struct Column {
    pub(super) name: String,
    #[serde(rename = "dataType")]
    pub(super) data_type: String,
}

#[derive(Deserialize)]
struct Chunk {
    output: StatementOutput,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StatementOutput {
    statement_index: u32,
    // Missing metadata differs from the genuine (possibly empty) header.
    #[serde(default)]
    columns: Option<Vec<Column>>,
    #[serde(default)]
    rows: Vec<Vec<Value>>,
    #[serde(default)]
    truncated: bool,
}

pub(super) fn collect_query_chunks(
    chunks: impl IntoIterator<Item = Result<Vec<u8>, String>>,
    limit: u32,
    mut truncated: bool,
) -> Result<(Vec<Column>, Vec<Vec<Value>>, bool), String> {
    let mut columns = None;
    let mut row_width = None;
    let mut rows = Vec::new();
    for bytes in chunks {
        let chunk: Chunk = serde_json::from_slice(&bytes?).map_err(|_| INVALID_RESULT)?;
        let output = chunk.output;
        if output.statement_index != 0 {
            return Err("Rune Web displays one SQL statement at a time.".into());
        }
        // Providers can emit a header first and repeat it with the terminal
        // metadata, or publish the authoritative header at completion.
        if let Some(header) = output.columns {
            match columns.as_ref() {
                Some(current) if current != &header => return Err(CHANGED_COLUMNS.into()),
                None => columns = Some(header),
                _ => {}
            }
        }
        // Rejected/malformed later rows must not become invisible because
        // the UI retained only the first page.
        for row in &output.rows {
            if row_width
                .replace(row.len())
                .is_some_and(|width| width != row.len())
            {
                return Err(INVALID_RESULT.into());
            }
        }
        let remaining = (limit as usize).saturating_sub(rows.len());
        truncated |= output.truncated || output.rows.len() > remaining;
        rows.extend(output.rows.into_iter().take(remaining));
    }
    let columns = columns.ok_or(MISSING_COLUMNS)?;
    if row_width.is_some_and(|width| width != columns.len()) {
        return Err(INVALID_RESULT.into());
    }
    Ok((columns, rows, truncated))
}

#[cfg(test)]
mod tests;
