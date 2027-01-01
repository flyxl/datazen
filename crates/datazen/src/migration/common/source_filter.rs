//! Shared structured predicates for Sync and Transfer. Each domain still
//! owns its payload shape, recordset rules, errors and execution authorization.

use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use datazen_driver_api::filters::{FilterCondition, FilterConnector, FilterOperator};
use datazen_driver_api::sql_identifiers::quote_ident_sql;
use datazen_driver_api::{TableSchema, Value};
use serde::{Deserialize, Serialize};

const MAX_CONDITIONS: usize = 32;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Condition {
    pub column: String,
    pub operator: FilterOperator,
    #[serde(default)]
    pub value: serde_json::Value,
}

/// Error labels retain the two existing domain contracts, without coupling
/// this shared layer to either domain's error enum.
pub(crate) struct SourceFilterRules {
    prefix: &'static str,
    unsupported_prefix: &'static str,
}

pub(crate) const TRANSFER: SourceFilterRules = SourceFilterRules {
    prefix: "source filter",
    unsupported_prefix: "source filter",
};
pub(crate) const SYNC: SourceFilterRules = SourceFilterRules {
    prefix: "sync filter",
    unsupported_prefix: "sync source filter",
};

pub(crate) fn joiner(logic: FilterConnector) -> &'static str {
    match logic {
        FilterConnector::And => " AND ",
        FilterConnector::Or => " OR ",
    }
}

impl SourceFilterRules {
    fn error(&self, message: &str) -> String {
        format!("{} {message}", self.prefix)
    }

    pub(crate) fn encode(&self, filters: Vec<FilterCondition>) -> Result<Vec<Condition>, String> {
        filters
            .into_iter()
            .map(|condition| {
                Ok(Condition {
                    column: condition.column,
                    operator: condition.operator,
                    value: self.value_to_json(&condition.value)?,
                })
            })
            .collect()
    }

    pub(crate) fn validate(
        &self,
        conditions: &[Condition],
        schema: &TableSchema,
    ) -> Result<(), String> {
        if conditions.len() > MAX_CONDITIONS {
            return Err(self.error(&format!("supports at most {MAX_CONDITIONS} conditions")));
        }
        for condition in conditions {
            if condition.column.trim().is_empty() {
                return Err(self.error("column is required"));
            }
            if !schema
                .columns
                .iter()
                .any(|column| column.name == condition.column)
            {
                return Err(self.error(&format!(
                    "column '{}' is not present in the source table",
                    condition.column
                )));
            }
            self.validate_condition(condition)?;
        }
        Ok(())
    }

    fn validate_condition(&self, condition: &Condition) -> Result<(), String> {
        match condition.operator {
            FilterOperator::IsNull | FilterOperator::IsNotNull => Ok(()),
            FilterOperator::In => {
                if self.in_values(&condition.value)?.is_empty() {
                    Err(self.error("IN requires at least one value"))
                } else {
                    Ok(())
                }
            }
            _ => {
                if condition.value.is_null()
                    || matches!(&condition.value, serde_json::Value::String(value) if value.is_empty())
                {
                    return Err(self.error("condition requires a value"));
                }
                Ok(())
            }
        }
    }

    /// Render only the structured conditions. The caller composes its
    /// recordset and joins the parts. Placeholder errors remain the domain's
    /// original error type, while shared validation is mapped at this boundary.
    pub(crate) fn build_parts<E>(
        &self,
        conditions: &[Condition],
        quote: char,
        start_index: usize,
        column_type: &impl Fn(&str) -> Option<String>,
        placeholder: &mut impl FnMut(usize, Option<&str>) -> Result<String, E>,
        validation: impl Fn(String) -> E,
    ) -> Result<(Vec<String>, Vec<Value>, usize), E> {
        let mut params = Vec::new();
        let mut parts = Vec::with_capacity(conditions.len());
        let mut next = start_index;
        for condition in conditions {
            self.validate_condition(condition).map_err(&validation)?;
            let column = quote_ident_sql(&condition.column, quote);
            let data_type = column_type(&condition.column);
            let part = match condition.operator {
                FilterOperator::Eq
                | FilterOperator::Ne
                | FilterOperator::Gt
                | FilterOperator::Lt
                | FilterOperator::Gte
                | FilterOperator::Lte
                | FilterOperator::Like => {
                    let op = match condition.operator {
                        FilterOperator::Eq => "=",
                        FilterOperator::Ne => "!=",
                        FilterOperator::Gt => ">",
                        FilterOperator::Lt => "<",
                        FilterOperator::Gte => ">=",
                        FilterOperator::Lte => "<=",
                        FilterOperator::Like => "LIKE",
                        _ => unreachable!(),
                    };
                    let value = self.scalar_value(&condition.value).map_err(&validation)?;
                    let marker = placeholder(next, data_type.as_deref())?;
                    next += 1;
                    params.push(value);
                    format!("({column} {op} {marker})")
                }
                FilterOperator::In => {
                    let values = self.in_values(&condition.value).map_err(&validation)?;
                    let markers = values
                        .into_iter()
                        .map(|value| {
                            let marker = placeholder(next, data_type.as_deref())?;
                            next += 1;
                            params.push(value);
                            Ok(marker)
                        })
                        .collect::<Result<Vec<_>, E>>()?;
                    format!("({column} IN ({}))", markers.join(", "))
                }
                FilterOperator::IsNull => format!("({column} IS NULL)"),
                FilterOperator::IsNotNull => format!("({column} IS NOT NULL)"),
                operator => {
                    return Err(validation(format!(
                        "{} does not support the '{}' operator",
                        self.unsupported_prefix,
                        operator.as_str()
                    )));
                }
            };
            parts.push(part);
        }
        Ok((parts, params, next))
    }

    pub(crate) fn scalar_value(&self, value: &serde_json::Value) -> Result<Value, String> {
        if value.is_array() {
            return Err(self.error("comparison requires one scalar value"));
        }
        self.json_to_value(value)
    }

    pub(crate) fn in_values(&self, value: &serde_json::Value) -> Result<Vec<Value>, String> {
        match value {
            serde_json::Value::Array(values) => values
                .iter()
                .map(|value| self.json_to_value(value))
                .collect(),
            serde_json::Value::String(value) => Ok(value
                .split(',')
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(|value| Value::String(value.to_string()))
                .collect()),
            _ => Err(self.error("IN requires an array or comma-separated string")),
        }
    }

    pub(crate) fn value_to_json(&self, value: &Value) -> Result<serde_json::Value, String> {
        Ok(match value {
            Value::Null => serde_json::Value::Null,
            Value::Bool(value) => serde_json::Value::Bool(*value),
            Value::Integer(value) => serde_json::Value::Number((*value).into()),
            Value::Float(value) => serde_json::Number::from_f64(*value)
                .map(serde_json::Value::Number)
                .ok_or_else(|| self.error("float is not finite"))?,
            Value::String(value) | Value::Timestamp(value) => {
                serde_json::Value::String(value.clone())
            }
            Value::Bytes(value) => serde_json::json!({
                "$datazenType": "bytes",
                "encoding": "base64",
                "value": BASE64.encode(value),
            }),
            Value::Json(value) => value.clone(),
        })
    }

    pub(crate) fn json_to_value(&self, value: &serde_json::Value) -> Result<Value, String> {
        Ok(match value {
            serde_json::Value::Null => Value::Null,
            serde_json::Value::Bool(value) => Value::Bool(*value),
            serde_json::Value::Number(value) => value
                .as_i64()
                .map(Value::Integer)
                .or_else(|| value.as_f64().map(Value::Float))
                .ok_or_else(|| self.error("number is out of range"))?,
            serde_json::Value::String(value) => Value::String(value.clone()),
            serde_json::Value::Object(value)
                if value.get("$datazenType")
                    == Some(&serde_json::Value::String("bytes".into()))
                    && value.get("encoding")
                        == Some(&serde_json::Value::String("base64".into())) =>
            {
                let encoded = value
                    .get("value")
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| self.error("bytes value is required"))?;
                Value::Bytes(
                    BASE64
                        .decode(encoded)
                        .map_err(|_| self.error("bytes value is invalid base64"))?,
                )
            }
            _ => return Err(self.error("IN values must be scalar")),
        })
    }
}

#[cfg(all(test, feature = "data_sync", feature = "data_transfer"))]
mod tests;
