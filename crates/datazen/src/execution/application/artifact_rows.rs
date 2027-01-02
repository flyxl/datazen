use datazen_driver_api::{resource::ResultChunk, Value};
use serde_json::Value as Json;

/// Decode the common JSON scalars without routing each cell through serde's
/// untagged-enum content buffer. Compound values retain the generic fallback
/// so the existing `Value` wire interpretation stays authoritative.
pub(crate) fn decode_cell(value: Json) -> Result<Option<Value>, ()> {
    match value {
        Json::Null => Ok(None),
        Json::Bool(value) => Ok(Some(Value::Bool(value))),
        Json::Number(number) => {
            if let Some(value) = number.as_i64() {
                Ok(Some(Value::Integer(value)))
            } else if let Some(value) = number.as_f64() {
                Ok(Some(Value::Float(value)))
            } else {
                serde_json::from_value(Json::Number(number))
                    .map(Some)
                    .map_err(|_| ())
            }
        }
        Json::String(value) => Ok(Some(Value::String(value))),
        other => serde_json::from_value(other).map(Some).map_err(|_| ()),
    }
}

/// Move a row-shaped JSON payload into its typed cells. The nested arrays are
/// the stable table result shape; malformed outer or row shapes remain errors.
pub(crate) fn decode_rows(rows: Json) -> Result<Vec<Vec<Option<Value>>>, ()> {
    let Json::Array(rows) = rows else {
        return Err(());
    };
    rows.into_iter()
        .map(|row| {
            let Json::Array(cells) = row else {
                return Err(());
            };
            cells.into_iter().map(decode_cell).collect()
        })
        .collect()
}

/// Tagged and untagged runtime row chunks, or a command result in batch order.
pub fn decode_result_chunk(mut output: Json) -> Option<ResultChunk> {
    let Some(rows) = output.get_mut("rows") else {
        return serde_json::from_value(output).ok();
    };
    let rows = decode_rows(std::mem::replace(rows, Json::Array(Vec::new()))).ok()?;
    let mut chunk: ResultChunk = serde_json::from_value(output).ok()?;
    chunk.rows = rows;
    Some(chunk)
}

#[cfg(test)]
mod tests;
