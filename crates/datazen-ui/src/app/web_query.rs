use serde::Deserialize;
use serde_json::Value;

pub(super) const INVALID_RESULT: &str = "The server returned an invalid query result.";
const MISSING_COLUMNS: &str = "The server did not publish query column metadata.";
const CHANGED_COLUMNS: &str = "The server changed the query column metadata.";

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
    #[serde(default)]
    columns: Option<Vec<Column>>,
    #[serde(default)]
    rows: Vec<Vec<Value>>,
    #[serde(default)]
    truncated: bool,
}

pub(super) const NO_RESULT: &str = "The server did not publish a query result.";

type CollectedQuery = (Vec<Column>, Vec<Vec<Value>>, bool);

struct QueryAccumulator {
    limit: u32,
    columns: Option<Vec<Column>>,
    row_width: Option<usize>,
    rows: Vec<Vec<Value>>,
    truncated: bool,
}

impl QueryAccumulator {
    fn new(limit: u32) -> Self {
        Self {
            limit,
            columns: None,
            row_width: None,
            rows: Vec::new(),
            truncated: false,
        }
    }

    fn push(&mut self, bytes: &[u8]) -> Result<(), String> {
        let chunk: Chunk = serde_json::from_slice(bytes).map_err(|_| INVALID_RESULT)?;
        let output = chunk.output;
        if output.statement_index != 0 {
            return Err("Rune Web displays one SQL statement at a time.".into());
        }
        if let Some(header) = output.columns {
            match self.columns.as_ref() {
                Some(current) if current != &header => return Err(CHANGED_COLUMNS.into()),
                None => self.columns = Some(header),
                _ => {}
            }
        }
        for row in &output.rows {
            if self
                .row_width
                .replace(row.len())
                .is_some_and(|width| width != row.len())
            {
                return Err(INVALID_RESULT.into());
            }
        }
        let remaining = (self.limit as usize).saturating_sub(self.rows.len());
        self.truncated |= output.truncated || output.rows.len() > remaining;
        self.rows.extend(output.rows.into_iter().take(remaining));
        Ok(())
    }

    fn finish(self, server_truncated: bool) -> Result<CollectedQuery, String> {
        let columns = self.columns.ok_or(MISSING_COLUMNS)?;
        if self.row_width.is_some_and(|width| width != columns.len()) {
            return Err(INVALID_RESULT.into());
        }
        Ok((columns, self.rows, self.truncated || server_truncated))
    }
}

#[derive(Default)]
pub(super) struct QueryCapture(Option<Result<QueryAccumulator, String>>);

impl QueryCapture {
    pub(super) fn has_chunks(&self) -> bool {
        self.0.is_some()
    }

    pub(super) fn accept(
        &mut self,
        limit: Option<u32>,
        bytes: impl FnOnce() -> Result<Vec<u8>, String>,
    ) {
        let previous = self.0.take().unwrap_or_else(|| {
            limit
                .map(QueryAccumulator::new)
                .ok_or_else(|| INVALID_RESULT.into())
        });
        self.0 = Some(previous.and_then(|mut accumulator| {
            if limit != Some(accumulator.limit) {
                return Err(INVALID_RESULT.into());
            }
            accumulator.push(&bytes()?)?;
            Ok(accumulator)
        }));
    }

    pub(super) fn finish(
        self,
        limit: u32,
        server_truncated: bool,
    ) -> Result<CollectedQuery, String> {
        let accumulator = self.0.ok_or(NO_RESULT)??;
        if accumulator.limit != limit {
            return Err(INVALID_RESULT.into());
        }
        accumulator.finish(server_truncated)
    }
}

#[cfg(test)]
mod tests;
