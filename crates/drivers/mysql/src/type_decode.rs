//! MySQL text column decoding and Row → DriverValue conversion.

use datazen_driver_api::*;
use sqlx::mysql::MySqlRow;
use sqlx::{error::UnexpectedNullError, Column, Decode, MySql, Row};

const JS_MAX_SAFE_INT: i64 = 9_007_199_254_740_991;
const JS_MIN_SAFE_INT: i64 = -9_007_199_254_740_991;

pub(crate) fn decode_mysql_text(row: &MySqlRow, col: &str) -> String {
    row.try_get::<String, _>(col)
        .or_else(|_| {
            row.try_get::<Vec<u8>, _>(col)
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        })
        .unwrap_or_default()
}

pub(crate) fn decode_mysql_text_opt(row: &MySqlRow, col: &str) -> Option<String> {
    row.try_get::<String, _>(col).ok().or_else(|| {
        row.try_get::<Vec<u8>, _>(col)
            .ok()
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    })
}

pub(crate) fn decode_mysql_text_idx(row: &MySqlRow, index: usize) -> String {
    row.try_get::<String, _>(index)
        .or_else(|_| {
            row.try_get::<Vec<u8>, _>(index)
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        })
        .unwrap_or_default()
}

/// MySQL can store zero and incomplete calendar dates in legacy SQL modes.
/// chrono rejects them, but presenting those real values as SQL NULL loses
/// data. Read the original cell only after normal calendar decoding fails.
fn legacy_mysql_temporal(row: &MySqlRow, index: usize, datetime: bool) -> Option<Value> {
    // SQLx's checked temporal decoder treats an all-zero binary date as NULL.
    // The unchecked byte decoder still rejects a real protocol NULL.
    let raw: &[u8] = row.try_get_unchecked(index).ok()?;
    // Wire text starts with the year; the binary length byte can only
    // be 0, 4, 7, or 11, never an ASCII digit.
    if raw.first().is_some_and(u8::is_ascii_digit) {
        return std::str::from_utf8(raw)
            .ok()
            .map(|s| Value::String(s.to_owned()));
    }
    let (&length, fields) = raw.split_first()?;
    if usize::from(length) != fields.len() {
        return None;
    }
    let (mut text, clock) = match fields {
        [] => ("0000-00-00".to_owned(), &[][..]),
        [lo, hi, month, day, clock @ ..] => (
            format!("{:04}-{month:02}-{day:02}", u16::from_le_bytes([*lo, *hi])),
            clock,
        ),
        _ => return None,
    };
    if datetime {
        match clock {
            [] => text.push_str(" 00:00:00"),
            [hour, minute, second] => {
                text.push_str(&format!(" {hour:02}:{minute:02}:{second:02}"));
            }
            [hour, minute, second, a, b, c, d] => {
                let micros = u32::from_le_bytes([*a, *b, *c, *d]);
                text.push_str(&format!(" {hour:02}:{minute:02}:{second:02}.{micros:06}"));
            }
            _ => return None,
        }
    } else if !clock.is_empty() {
        return None;
    }
    Some(Value::String(text))
}

impl super::MysqlDriver {
    pub(crate) fn safe_integer(v: i64) -> Value {
        if v > JS_MAX_SAFE_INT || v < JS_MIN_SAFE_INT {
            Value::String(v.to_string())
        } else {
            Value::Integer(v)
        }
    }

    /// Bind `Value` params into a sqlx MySQL query (`?` placeholders).
    pub(crate) fn bind_values<'q>(
        mut query: sqlx::query::Query<'q, MySql, sqlx::mysql::MySqlArguments>,
        params: &'q [Value],
    ) -> sqlx::query::Query<'q, MySql, sqlx::mysql::MySqlArguments> {
        for p in params {
            query = match p {
                Value::Null => query.bind(Option::<String>::None),
                Value::Bool(b) => query.bind(*b),
                Value::Integer(i) => query.bind(*i),
                Value::Float(f) => query.bind(*f),
                Value::String(s) | Value::Timestamp(s) => query.bind(s.as_str()),
                Value::Bytes(b) => query.bind(b.as_slice()),
                Value::Json(j) => query.bind(j),
            };
        }
        query
    }

    pub(crate) fn columns_of_row(row: &sqlx::mysql::MySqlRow) -> Vec<ColumnInfo> {
        row.columns()
            .iter()
            .map(|c| ColumnInfo {
                name: c.name().to_string(),
                data_type: c.type_info().to_string(),
                nullable: true,
            })
            .collect()
    }

    pub(crate) fn decode_rows(
        rows: &[sqlx::mysql::MySqlRow],
        inline_table: bool,
    ) -> (Vec<ColumnInfo>, Vec<Vec<Option<Value>>>) {
        let columns: Vec<ColumnInfo> = rows.first().map(Self::columns_of_row).unwrap_or_default();

        let result_rows: Vec<Vec<Option<Value>>> = rows
            .iter()
            .map(|row| {
                row.columns()
                    .iter()
                    .enumerate()
                    .map(|(i, col)| {
                        // SQLx's is_null also marks zero dates as null. The
                        // borrowed bytes decoder checks real protocol NULL only.
                        if inline_table
                            && row.try_get_raw(i).is_ok_and(|raw| {
                                <&[u8] as Decode<'_, MySql>>::decode(raw)
                                    .is_err_and(|error| error.is::<UnexpectedNullError>())
                            })
                        {
                            return Some(Value::Null);
                        }
                        let debug_name = format!("{:?}", col.type_info());
                        let display_name = col.type_info().to_string();
                        let upper = format!("{} {}", debug_name, display_name).to_uppercase();
                        let native = display_name.to_ascii_uppercase();
                        if native.contains("BLOB") || native.contains("BINARY") {
                            return row.try_get::<Vec<u8>, _>(i).ok().map(Value::Bytes);
                        }
                        match upper.as_str() {
                            s if s.contains("BIGINT") || s.contains("INT8") => row
                                .try_get::<i64, _>(i)
                                .ok()
                                .map(Self::safe_integer)
                                .or_else(|| {
                                    row.try_get::<u64, _>(i).ok().map(|v| {
                                        if v > JS_MAX_SAFE_INT as u64 {
                                            Value::String(v.to_string())
                                        } else {
                                            Value::Integer(v as i64)
                                        }
                                    })
                                })
                                .or_else(|| row.try_get::<String, _>(i).ok().map(Value::String)),
                            s if s.contains("MEDIUMINT") => {
                                // MEDIUMINT: 3 bytes, sqlx reads as i32/u32
                                row.try_get::<i32, _>(i)
                                    .ok()
                                    .map(|v| Value::Integer(v as i64))
                                    .or_else(|| {
                                        row.try_get::<u32, _>(i)
                                            .ok()
                                            .map(|v| Value::Integer(v as i64))
                                    })
                                    .or_else(|| row.try_get::<String, _>(i).ok().map(Value::String))
                            }
                            s if s.contains("SMALLINT") => {
                                // SMALLINT: 2 bytes — only use i16/u16
                                row.try_get::<i16, _>(i)
                                    .ok()
                                    .map(|v| Value::Integer(v as i64))
                                    .or_else(|| {
                                        row.try_get::<u16, _>(i)
                                            .ok()
                                            .map(|v| Value::Integer(v as i64))
                                    })
                                    .or_else(|| row.try_get::<String, _>(i).ok().map(Value::String))
                            }
                            s if s.contains("TINYINT") => {
                                // TINYINT: 1 byte — only use i8/u8
                                row.try_get::<i8, _>(i)
                                    .ok()
                                    .map(|v| Value::Integer(v as i64))
                                    .or_else(|| {
                                        row.try_get::<u8, _>(i)
                                            .ok()
                                            .map(|v| Value::Integer(v as i64))
                                    })
                                    .or_else(|| row.try_get::<String, _>(i).ok().map(Value::String))
                            }
                            s if s.contains("INT") => {
                                // INT: 4 bytes — only use i32/u32
                                row.try_get::<i32, _>(i)
                                    .ok()
                                    .map(|v| Value::Integer(v as i64))
                                    .or_else(|| {
                                        row.try_get::<u32, _>(i)
                                            .ok()
                                            .map(|v| Value::Integer(v as i64))
                                    })
                                    .or_else(|| row.try_get::<String, _>(i).ok().map(Value::String))
                            }
                            s if s.contains("DOUBLE") => {
                                // DOUBLE: 8 bytes
                                row.try_get::<f64, _>(i).ok().map(Value::Float).or_else(|| {
                                    row.try_get::<String, _>(i)
                                        .ok()
                                        .and_then(|s| s.parse::<f64>().ok())
                                        .map(Value::Float)
                                })
                            }
                            s if s.contains("FLOAT") => {
                                // FLOAT: 4 bytes — use f32, then convert to f64
                                row.try_get::<f32, _>(i)
                                    .ok()
                                    .map(|v| Value::Float(v as f64))
                                    .or_else(|| {
                                        row.try_get::<String, _>(i)
                                            .ok()
                                            .and_then(|s| s.parse::<f64>().ok())
                                            .map(Value::Float)
                                    })
                            }
                            // MySQL transmits DECIMAL as exact ASCII in both wire modes.
                            s if s.contains("DECIMAL") || s.contains("NUMERIC") => row
                                .try_get_unchecked::<String, _>(i)
                                .ok()
                                .map(Value::String),
                            s if s.contains("BIT") => row.try_get::<u64, _>(i).ok().map(|bits| {
                                if bits > JS_MAX_SAFE_INT as u64 {
                                    Value::String(bits.to_string())
                                } else {
                                    Value::Integer(bits as i64)
                                }
                            }),
                            s if s.contains("BOOL") || s.contains("BOOLEAN") => {
                                row.try_get::<bool, _>(i).ok().map(Value::Bool)
                            }
                            s if s.contains("DATE")
                                && !s.contains("DATETIME")
                                && !s.contains("TIMESTAMP") =>
                            {
                                row.try_get::<chrono::NaiveDate, _>(i)
                                    .ok()
                                    .map(|d| Value::String(d.format("%Y-%m-%d").to_string()))
                                    .or_else(|| legacy_mysql_temporal(row, i, false))
                            }
                            s if s.contains("DATETIME") || s.contains("TIMESTAMP") => row
                                .try_get::<chrono::NaiveDateTime, _>(i)
                                .ok()
                                .map(|dt| {
                                    Value::String(dt.format("%Y-%m-%d %H:%M:%S%.f").to_string())
                                })
                                .or_else(|| legacy_mysql_temporal(row, i, true)),
                            s if s.contains("TIME") => row
                                .try_get::<sqlx::mysql::types::MySqlTime, _>(i)
                                .ok()
                                .map(|value| {
                                    let sign = if value.sign().is_negative() { "-" } else { "" };
                                    let mut text = format!(
                                        "{sign}{:02}:{:02}:{:02}",
                                        value.hours(),
                                        value.minutes(),
                                        value.seconds()
                                    );
                                    if value.microseconds() != 0 {
                                        text.push_str(&format!(".{:06}", value.microseconds()));
                                    }
                                    Value::String(text)
                                }),
                            s if s.contains("YEAR") => row
                                .try_get::<u16, _>(i)
                                .ok()
                                .map(|v| Value::Integer(v as i64))
                                .or_else(|| {
                                    row.try_get::<i16, _>(i)
                                        .ok()
                                        .map(|v| Value::Integer(v as i64))
                                })
                                .or_else(|| row.try_get::<String, _>(i).ok().map(Value::String)),
                            s if s.contains("JSON") => row
                                .try_get::<serde_json::Value, _>(i)
                                .ok()
                                .map(Value::Json)
                                .or_else(|| row.try_get::<String, _>(i).ok().map(Value::String)),
                            _ => {
                                // Only try String for the catch-all; i64/f64 try_get can
                                // panic in sqlx-mysql if column byte-size doesn't match.
                                row.try_get::<String, _>(i).ok().map(Value::String)
                            }
                        }
                    })
                    .collect()
            })
            .collect();

        (columns, result_rows)
    }
}
