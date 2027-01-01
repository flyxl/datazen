use super::context::WorkflowContext;
use crate::workflow::domain::model::MergeSource;
use datazen_driver_api::{MultiQueryResult, Value as Cell};
use serde_json::Value;

/// Resolve a command step's input. SQL-shaped fields use the shared SQL-aware
/// renderer; every other field keeps the legacy workflow substitution exactly.
pub(in crate::workflow) fn resolve_command_input_templates(
    value: &serde_json::Value,
    context: &WorkflowContext,
    dialect: crate::sql_template::SqlTemplateDialect,
) -> Result<serde_json::Value, String> {
    resolve_command_value(value, context, dialect, false)
}

fn resolve_command_value(
    value: &serde_json::Value,
    context: &WorkflowContext,
    dialect: crate::sql_template::SqlTemplateDialect,
    is_sql: bool,
) -> Result<serde_json::Value, String> {
    match value {
        serde_json::Value::String(s) => {
            if is_sql {
                return Ok(serde_json::Value::String(
                    crate::sql_template::render_sql_template_with_resolver(s, dialect, |expr| {
                        context.resolve_expression_value(expr)
                    })?,
                ));
            }
            Ok(serde_json::Value::String(context.resolve_template(s)?))
        }
        serde_json::Value::Array(items) => {
            if is_sql {
                return Err("a SQL template must be a string".into());
            }
            Ok(serde_json::Value::Array(
                items
                    .iter()
                    .map(|item| resolve_command_value(item, context, dialect, false))
                    .collect::<Result<_, _>>()?,
            ))
        }
        serde_json::Value::Object(map) => {
            if is_sql {
                return Err("a SQL template must be a string".into());
            }
            let mut out = serde_json::Map::new();
            for (key, item) in map {
                let child_is_sql = crate::sql_template::is_sql_template_key(key);
                out.insert(
                    key.clone(),
                    resolve_command_value(item, context, dialect, child_is_sql)?,
                );
            }
            Ok(serde_json::Value::Object(out))
        }
        other => Ok(other.clone()),
    }
}

/// Resolve template expressions in a merge source's string fields.
pub(in crate::workflow) fn merge_template_resolve(
    source: &MergeSource,
    context: &WorkflowContext,
) -> Result<MergeSource, String> {
    let mut columns = serde_json::Map::new();
    for (k, v) in &source.columns {
        columns.insert(
            k.clone(),
            match v {
                serde_json::Value::String(s) => {
                    serde_json::Value::String(context.resolve_template(s)?)
                }
                other => other.clone(),
            },
        );
    }
    Ok(MergeSource {
        source: context.resolve_template(&source.source)?,
        columns,
        add: resolve_map_templates(&source.add, context)?,
    })
}

fn resolve_map_templates(
    map: &serde_json::Map<String, serde_json::Value>,
    context: &WorkflowContext,
) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    let mut out = serde_json::Map::new();
    for (k, v) in map {
        out.insert(
            k.clone(),
            match v {
                serde_json::Value::String(s) => {
                    serde_json::Value::String(context.resolve_template(s)?)
                }
                other => other.clone(),
            },
        );
    }
    Ok(out)
}

pub(in crate::workflow) fn normalize_query_result(data: Value) -> Result<Value, String> {
    let multi: MultiQueryResult = serde_json::from_value(data)
        .map_err(|e| format!("failed to decode query command result: {e}"))?;
    let result = multi
        .results
        .into_iter()
        .next()
        .ok_or_else(|| "Query command returned no statement result".to_string())?;
    let columns = result.columns;
    let rows_count = result.rows.len();
    let rows = result
        .rows
        .into_iter()
        .map(|row| {
            let cells = row.into_iter().chain(std::iter::repeat_with(|| None));
            // The name-keyed workflow DSL keeps the last duplicate alias.
            let pairs = columns.iter().zip(cells).map(|(column, cell)| {
                let value = match cell {
                    Some(Cell::Json(value)) => value,
                    Some(cell) => serde_json::to_value(cell).unwrap_or(Value::Null),
                    None => Value::Null,
                };
                (column.name.clone(), value)
            });
            Value::Object(pairs.collect())
        })
        .collect();
    Ok(Value::Object(
        [
            ("rows".into(), Value::Array(rows)),
            ("rows_count".into(), rows_count.into()),
            ("columns".into(), serde_json::json!(columns)),
            ("execution_time_ms".into(), result.execution_time_ms.into()),
            ("truncated".into(), result.truncated.into()),
        ]
        .into_iter()
        .collect(),
    ))
}

#[cfg(test)]
mod tests;
