//! Exact, whole SSCAN / ZSCAN batches for browse-only UI state.
use super::{ConnectionHandle, DatabaseDriver};
use datazen_driver_api::DriverError;
use datazen_ui_api::native_kv::{KvMemberKind, KvMemberPage, KvMemberRows};
use serde_json::{json, Value};

const BUDGET: &str =
    "Redis member batch exceeds the browsing limit. Narrow the pattern and try again.";
const INVALID: &str = "Redis returned an invalid member batch.";

fn args(db: u32, key: &str, cursor: u64, pattern: &str) -> Result<Value, &'static str> {
    if pattern.len() > 512 {
        return Err("Redis member filter is too long.");
    }
    let mut value = json!({"strict":true, "dbIndex":db, "key":key, "cursor":cursor, "count":16});
    if !pattern.is_empty() {
        value["matchPattern"] = json!(pattern);
    }
    Ok(value)
}

pub(super) async fn scan(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    db: u32,
    key: &str,
    kind: KvMemberKind,
    cursor: u64,
    pattern: &str,
) -> Result<KvMemberPage, String> {
    let cmd = match kind {
        KvMemberKind::Set => "set_scan",
        KvMemberKind::ZSet => "zset_scan",
    };
    let data = driver
        .execute_command(handle, cmd, args(db, key, cursor, pattern)?)
        .await
        .map_err(|err| match err {
            DriverError::QueryFailed(s) if s == BUDGET => BUDGET,
            DriverError::QueryFailed(s)
                if s == "Redis member browsing requires valid UTF-8 text." =>
            {
                "Redis member browsing requires valid UTF-8 text."
            }
            DriverError::QueryFailed(s) if s == "Redis returned an invalid member scan reply." => {
                INVALID
            }
            _ => "Redis member scan failed. Check the connection, key type and read permissions.",
        })?
        .data;
    page(kind, data).map_err(str::to_owned)
}

fn page(kind: KvMemberKind, value: Value) -> Result<KvMemberPage, &'static str> {
    let cursor = value.get("cursor").and_then(Value::as_u64).ok_or(INVALID)?;
    let members = value
        .get("members")
        .and_then(Value::as_array)
        .ok_or(INVALID)?;
    if members.len() > 512 {
        return Err(BUDGET);
    }
    let mut bytes = 0usize;
    let mut retain = |s: &str| {
        bytes = bytes.saturating_add(s.len());
        if bytes > 256 * 1024 {
            Err(BUDGET)
        } else {
            Ok(s.to_owned())
        }
    };
    let rows = match kind {
        KvMemberKind::Set => KvMemberRows::Set(
            members
                .iter()
                .map(|v| retain(v.as_str().ok_or(INVALID)?))
                .collect::<Result<_, _>>()?,
        ),
        KvMemberKind::ZSet => KvMemberRows::ZSet(
            members
                .iter()
                .map(|v| {
                    let member = retain(v.get("member").and_then(Value::as_str).ok_or(INVALID)?)?;
                    let score = match v.get("score") {
                        Some(Value::Null) => None,
                        Some(Value::Number(n)) => Some(retain(&n.to_string())?),
                        _ => return Err(INVALID),
                    };
                    Ok((member, score))
                })
                .collect::<Result<_, _>>()?,
        ),
    };
    Ok(KvMemberPage { cursor, rows })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn request_retains_glob_and_all_cursor_bits() {
        assert_eq!(
            args(2, "k", u64::MAX, " [a-Z]* ").unwrap(),
            json!({"dbIndex":2,"strict":true,"key":"k","count":16,"cursor":u64::MAX,"matchPattern":" [a-Z]* "})
        );
        assert!(args(0, "k", 0, "").unwrap().get("matchPattern").is_none());
        assert!(args(0, "k", 0, &"界".repeat(171)).is_err());
    }
    #[test]
    fn whole_batches_or_errors_only() {
        assert_eq!(
            page(KvMemberKind::Set, json!({"cursor":u64::MAX,"members":[]}))
                .unwrap()
                .cursor,
            u64::MAX
        );
        assert!(page(
            KvMemberKind::Set,
            json!({"cursor":0,"members":["good",false]})
        )
        .is_err());
        assert_eq!(
            page(
                KvMemberKind::Set,
                json!({"cursor":10,"members":vec!["x";513]})
            ),
            Err(BUDGET)
        );
        assert_eq!(
            page(
                KvMemberKind::Set,
                json!({"cursor":10,"members":["x".repeat(256*1024+1)]})
            ),
            Err(BUDGET)
        );
        let p = page(
            KvMemberKind::ZSet,
            json!({"cursor":0,"members":[{"member":"�","score":null}]}),
        )
        .unwrap();
        assert_eq!(p.rows, KvMemberRows::ZSet(vec![("�".into(), None)]));
        assert!(page(
            KvMemberKind::ZSet,
            json!({"cursor":0,"members":[{"member":"a"}]})
        )
        .is_err());
    }
}
