//! Strict, bounded text-only collection scans for the read-only workbench.

use redis::{AsyncCommands, Value};
use serde::Serialize;

pub(crate) const COUNT: u32 = 16;
pub(crate) const MAX_ROWS: usize = 512;
pub(crate) const MAX_BYTES: usize = 256 * 1024;
pub(crate) const OVER_LIMIT: &str =
    "Redis member batch exceeds the browsing limit. Narrow the pattern and try again.";
pub(crate) const BAD_SHAPE: &str = "Redis returned an invalid member scan reply.";
pub(crate) const BAD_TEXT: &str = "Redis member browsing requires valid UTF-8 text.";

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Set,
    ZSet,
}

#[derive(Debug, Serialize)]
pub(crate) struct ScoredMember {
    member: String,
    score: Option<f64>,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
enum Members {
    Set(Vec<String>),
    ZSet(Vec<ScoredMember>),
}

#[derive(Debug, Serialize)]
pub(crate) struct Batch {
    cursor: u64,
    members: Members,
}

fn cursor(value: &Value) -> Result<u64, &'static str> {
    fn decimal(text: &str) -> Result<u64, &'static str> {
        if text.is_empty() || text.len() > 20 || !text.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(BAD_SHAPE);
        }
        text.parse().map_err(|_| BAD_SHAPE)
    }
    match value {
        Value::Int(n) => u64::try_from(*n).map_err(|_| BAD_SHAPE),
        Value::BulkString(bytes) => decimal(std::str::from_utf8(bytes).map_err(|_| BAD_SHAPE)?),
        Value::SimpleString(text) => decimal(text),
        _ => Err(BAD_SHAPE),
    }
}

fn charge(budget: &mut usize, bytes: usize) -> Result<(), &'static str> {
    *budget = budget.checked_sub(bytes).ok_or(OVER_LIMIT)?;
    Ok(())
}

fn member<'a>(value: &'a Value, budget: &mut usize) -> Result<&'a str, &'static str> {
    match value {
        Value::BulkString(bytes) => {
            charge(budget, bytes.len())?;
            std::str::from_utf8(bytes).map_err(|_| BAD_TEXT)
        }
        Value::SimpleString(text) => {
            charge(budget, text.len())?;
            Ok(text)
        }
        _ => Err(BAD_SHAPE),
    }
}

fn score(value: &Value, budget: &mut usize) -> Result<Option<f64>, &'static str> {
    fn number(text: &str) -> Result<Option<f64>, &'static str> {
        match text {
            "inf" | "+inf" | "-inf" => Ok(None),
            _ => {
                let n = text.parse::<f64>().map_err(|_| BAD_SHAPE)?;
                n.is_finite().then_some(Some(n)).ok_or(BAD_SHAPE)
            }
        }
    }
    match value {
        Value::Double(n) if !n.is_nan() => {
            charge(budget, std::mem::size_of::<f64>())?;
            Ok(n.is_finite().then_some(*n))
        }
        Value::Int(n) => {
            charge(budget, std::mem::size_of::<i64>())?;
            Ok(Some(*n as f64))
        }
        Value::BulkString(_) | Value::SimpleString(_) => number(member(value, budget)?),
        _ => Err(BAD_SHAPE),
    }
}

fn parse(kind: Kind, reply: &Value) -> Result<Batch, &'static str> {
    let Value::Array(parts) = reply else {
        return Err(BAD_SHAPE);
    };
    let [next, Value::Array(values)] = parts.as_slice() else {
        return Err(BAD_SHAPE);
    };
    let cursor = cursor(next)?;
    let mut budget = MAX_BYTES;
    let members = match kind {
        Kind::Set => {
            if values.len() > MAX_ROWS {
                return Err(OVER_LIMIT);
            }
            Members::Set(
                values
                    .iter()
                    .map(|value| member(value, &mut budget).map(str::to_owned))
                    .collect::<Result<_, _>>()?,
            )
        }
        Kind::ZSet => {
            // Accept the flat alternating reply and homogeneous two-cell tuples.
            let nested = matches!(values.first(), Some(Value::Array(_)));
            let mut pair = |name: &Value, raw_score: &Value| {
                Ok(ScoredMember {
                    member: member(name, &mut budget)?.to_owned(),
                    score: score(raw_score, &mut budget)?,
                })
            };
            let rows = if nested {
                if values.len() > MAX_ROWS {
                    return Err(OVER_LIMIT);
                }
                values
                    .iter()
                    .map(|value| match value {
                        Value::Array(parts) if parts.len() == 2 => pair(&parts[0], &parts[1]),
                        _ => Err(BAD_SHAPE),
                    })
                    .collect::<Result<_, _>>()?
            } else {
                if values.len() > MAX_ROWS * 2 {
                    return Err(OVER_LIMIT);
                }
                if values.len() % 2 != 0 {
                    return Err(BAD_SHAPE);
                }
                values
                    .chunks_exact(2)
                    .map(|parts| pair(&parts[0], &parts[1]))
                    .collect::<Result<_, _>>()?
            };
            Members::ZSet(rows)
        }
    };
    Ok(Batch { cursor, members })
}

#[derive(Debug, Serialize)]
pub(crate) struct HashBatch {
    cursor: u64,
    entries: Vec<HashEntry>,
}

#[derive(Debug, Serialize)]
struct HashEntry {
    field: String,
    value: String,
}

fn parse_hash(reply: &Value) -> Result<HashBatch, &'static str> {
    let Value::Array(parts) = reply else {
        return Err(BAD_SHAPE);
    };
    let [next, Value::Array(values)] = parts.as_slice() else {
        return Err(BAD_SHAPE);
    };
    let cursor = cursor(next)?;
    if values.len() > MAX_ROWS * 2 {
        return Err(OVER_LIMIT);
    }
    if values.len() % 2 != 0 {
        return Err(BAD_SHAPE);
    }
    let mut budget = MAX_BYTES;
    let entries = values
        .chunks_exact(2)
        .map(|pair| {
            Ok(HashEntry {
                field: member(&pair[0], &mut budget)?.to_owned(),
                value: member(&pair[1], &mut budget)?.to_owned(),
            })
        })
        .collect::<Result<_, &'static str>>()?;
    Ok(HashBatch { cursor, entries })
}

pub(crate) async fn scan_hash<C>(
    conn: &mut C,
    key: &str,
    cursor: u64,
    pattern: Option<&str>,
) -> Result<HashBatch, String>
where
    C: AsyncCommands + redis::aio::ConnectionLike + Send,
{
    let mut cmd = redis::cmd("HSCAN");
    cmd.arg(key).arg(cursor).arg("COUNT").arg(COUNT);
    if let Some(pattern) = pattern {
        cmd.arg("MATCH").arg(pattern);
    }
    let reply: Value = cmd.query_async(conn).await.map_err(|e| e.to_string())?;
    parse_hash(&reply).map_err(str::to_owned)
}

pub(crate) async fn scan<C>(
    conn: &mut C,
    kind: Kind,
    key: &str,
    cursor: u64,
    pattern: Option<&str>,
) -> Result<Batch, String>
where
    C: AsyncCommands + redis::aio::ConnectionLike + Send,
{
    let mut cmd = redis::cmd(match kind {
        Kind::Set => "SSCAN",
        Kind::ZSet => "ZSCAN",
    });
    cmd.arg(key).arg(cursor).arg("COUNT").arg(COUNT);
    if let Some(pattern) = pattern {
        cmd.arg("MATCH").arg(pattern);
    }
    let reply: Value = cmd.query_async(conn).await.map_err(|e| e.to_string())?;
    parse(kind, &reply).map_err(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn bulk(text: &str) -> Value {
        Value::BulkString(text.as_bytes().to_vec())
    }

    fn reply(cursor: Value, rows: Vec<Value>) -> Value {
        Value::Array(vec![cursor, Value::Array(rows)])
    }

    #[test]
    fn hash_scan_preserves_whole_exact_text_or_returns_no_cursor() {
        let page = parse_hash(&reply(
            bulk("18446744073709551615"),
            vec![bulk(" alpha "), bulk(" � "), bulk(""), bulk("")],
        ))
        .unwrap();
        assert_eq!(
            serde_json::to_value(page).unwrap(),
            json!({
                "cursor":u64::MAX,"entries":[{"field":" alpha ","value":" � "},{"field":"","value":""}]
            })
        );
        assert_eq!(
            parse_hash(&reply(Value::Int(-1), vec![])).unwrap_err(),
            BAD_SHAPE
        );
        assert_eq!(
            parse_hash(&reply(Value::Int(3), vec![bulk("odd")])).unwrap_err(),
            BAD_SHAPE
        );
        for pair in [
            [Value::BulkString(vec![0xff]), bulk("v")],
            [bulk("f"), Value::BulkString(vec![0xff])],
        ] {
            assert_eq!(
                parse_hash(&reply(Value::Int(3), pair.into())).unwrap_err(),
                BAD_TEXT
            );
        }
        assert_eq!(
            parse_hash(&reply(Value::Int(3), vec![bulk("x"); MAX_ROWS * 2 + 2])).unwrap_err(),
            OVER_LIMIT
        );
        assert_eq!(
            parse_hash(&reply(
                Value::Int(3),
                vec![bulk("x"), bulk(&"x".repeat(MAX_BYTES))]
            ))
            .unwrap_err(),
            OVER_LIMIT
        );
    }

    #[test]
    fn cursor_is_unsigned_lossless_and_preserves_empty_continuations() {
        let page = parse(Kind::Set, &reply(bulk("18446744073709551615"), vec![])).unwrap();
        assert_eq!(
            serde_json::to_value(page).unwrap(),
            json!({"cursor": u64::MAX, "members": []})
        );
        assert_eq!(cursor(&Value::Int(-1)), Err(BAD_SHAPE));
        assert_eq!(cursor(&bulk("18446744073709551616")), Err(BAD_SHAPE));
        assert_eq!(cursor(&bulk("+1")), Err(BAD_SHAPE));
        assert_eq!(cursor(&bulk(" 1")), Err(BAD_SHAPE));
    }

    #[test]
    fn valid_text_is_exact_and_invalid_utf8_rejects_entire_batch() {
        let page = parse(
            Kind::Set,
            &reply(Value::Int(7), vec![bulk(""), bulk("�"), bulk(" a ")]),
        )
        .unwrap();
        assert_eq!(
            serde_json::to_value(page).unwrap(),
            json!({"cursor":7, "members":["", "�", " a "]})
        );
        assert_eq!(
            parse(
                Kind::Set,
                &reply(
                    Value::Int(7),
                    vec![bulk("first"), Value::BulkString(vec![0xff])]
                )
            )
            .unwrap_err(),
            BAD_TEXT
        );
        assert_eq!(
            parse(Kind::Set, &reply(Value::Int(7), vec![Value::Nil])).unwrap_err(),
            BAD_SHAPE
        );
    }

    #[test]
    fn scores_never_invent_zero_for_bad_input_or_infinity() {
        let page = parse(
            Kind::ZSet,
            &reply(
                Value::Int(0),
                vec![bulk("finite"), bulk("-4.25"), bulk("unknown"), bulk("+inf")],
            ),
        )
        .unwrap();
        assert_eq!(
            serde_json::to_value(page).unwrap(),
            json!({"cursor":0,"members":[
                {"member":"finite","score":-4.25},{"member":"unknown","score":null}
            ]})
        );
        assert!(parse(
            Kind::ZSet,
            &reply(
                Value::Int(0),
                vec![Value::Array(vec![
                    bulk("x"),
                    Value::Double(f64::NEG_INFINITY)
                ])]
            )
        )
        .is_ok());
        for bad_score in [bulk("broken"), bulk("NaN"), bulk("1e999"), Value::Nil] {
            assert_eq!(
                parse(
                    Kind::ZSet,
                    &reply(Value::Int(7), vec![bulk("first"), bad_score])
                )
                .unwrap_err(),
                BAD_SHAPE
            );
        }
        assert_eq!(
            parse(Kind::ZSet, &reply(Value::Int(7), vec![bulk("odd")])).unwrap_err(),
            BAD_SHAPE
        );
    }

    #[test]
    fn rejects_overwide_buckets_even_when_count_is_only_a_hint() {
        assert!(parse(Kind::Set, &reply(Value::Int(1), vec![bulk("x"); MAX_ROWS])).is_ok());
        assert_eq!(
            parse(
                Kind::Set,
                &reply(Value::Int(1), vec![bulk("x"); MAX_ROWS + 1])
            )
            .unwrap_err(),
            OVER_LIMIT
        );
        assert_eq!(
            parse(
                Kind::Set,
                &reply(Value::Int(0), vec![bulk(&"x".repeat(MAX_BYTES)), bulk("y")])
            )
            .unwrap_err(),
            OVER_LIMIT
        );
        assert_eq!(
            parse(
                Kind::ZSet,
                &reply(Value::Int(0), vec![bulk(&"x".repeat(MAX_BYTES)), bulk("1")])
            )
            .unwrap_err(),
            OVER_LIMIT
        );
    }
}
