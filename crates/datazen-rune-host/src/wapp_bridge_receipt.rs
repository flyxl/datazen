use serde::Serialize;
use serde_json::Value;
use std::io::{self, Write};

pub(super) const MAX_RECEIPT_BYTES: usize = 2 * 1024 * 1024;
pub(super) const RECEIPT_METADATA_RESERVE: usize = 4 * 1024;

/// Serialize into a counting writer that stops once the remaining response
/// budget is exceeded. This avoids allocating an encoded copy of a large row.
pub(super) fn serialized_size(value: &impl Serialize, limit: usize) -> Option<usize> {
    let mut writer = ByteBudget { written: 0, limit };
    serde_json::to_writer(&mut writer, value).ok()?;
    Some(writer.written)
}

/// Runtime artifacts carry driver result chunks inside `output`; the
/// artifact's own `rows` and `columns` fields are empty for those chunks.
/// Prefer direct artifact fields when present, then read the driver payload.
pub(super) fn result_columns<'a>(
    columns: &'a Value,
    output: Option<&'a Value>,
) -> Option<&'a Value> {
    if !columns.as_array().is_some_and(Vec::is_empty) && !columns.is_null() {
        return Some(columns);
    }
    output?.get("columns")
}

pub(super) fn result_rows<'a>(rows: &'a [Value], output: Option<&'a Value>) -> &'a [Value] {
    if !rows.is_empty() {
        return rows;
    }
    output
        .and_then(|value| value.get("rows"))
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

struct ByteBudget {
    written: usize,
    limit: usize,
}

impl Write for ByteBudget {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        if buffer.len() > self.limit.saturating_sub(self.written) {
            return Err(io::Error::other("serialized receipt exceeds byte limit"));
        }
        self.written += buffer.len();
        Ok(buffer.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
#[path = "wapp_bridge_receipt/tests.rs"]
mod tests;
