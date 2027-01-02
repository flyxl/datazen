use datazen_driver_api::resource::{ResourceError, ResultChunk};
use datazen_driver_api::{MultiQueryResult, StatementResult};

use super::BufferedReadOnlyHttpDriver;

fn execute_rows_affected(data: &serde_json::Value) -> Option<u64> {
    let map = data.as_object()?;
    if map.len() != 1 {
        return None;
    }
    map.get("rowsAffected")?.as_u64()
}

pub fn decode_command_result<D: BufferedReadOnlyHttpDriver>(
    data: &serde_json::Value,
) -> Result<(Vec<StatementResult>, Vec<ResultChunk>), ResourceError> {
    if let Ok(multi) = serde_json::from_value::<MultiQueryResult>(data.clone()) {
        let chunks = multi
            .results
            .iter()
            .enumerate()
            .map(|(statement_index, result)| ResultChunk {
                statement_index,
                sql: result.sql.clone(),
                rows: result.rows.clone(),
                rows_affected: result.rows_affected,
            })
            .collect();
        return Ok((multi.results, chunks));
    }

    if let Some(rows_affected) = execute_rows_affected(data) {
        return Ok((
            Vec::new(),
            vec![ResultChunk {
                statement_index: 0,
                sql: String::new(),
                rows: Vec::new(),
                rows_affected: Some(rows_affected),
            }],
        ));
    }

    Err(ResourceError::OperationNotSupported {
        driver: D::PROVIDER_ID.to_string(),
        operation: "execute_on_resource".to_string(),
        reason: D::unsupported_result_shape(&describe_shape(data)),
    })
}

fn describe_shape(data: &serde_json::Value) -> String {
    match data {
        serde_json::Value::Object(map) => {
            let mut keys: Vec<&str> = map.keys().map(String::as_str).collect();
            keys.sort_unstable();
            format!("an object with {} key(s) [{}]", keys.len(), keys.join(", "))
        }
        serde_json::Value::Array(items) => format!("an array of {} item(s)", items.len()),
        serde_json::Value::Null => "null".to_string(),
        serde_json::Value::String(_) => "a bare string".to_string(),
        serde_json::Value::Bool(_) | serde_json::Value::Number(_) => "a bare scalar".to_string(),
    }
}
