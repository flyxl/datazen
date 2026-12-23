//! Strict Hash browse reads, separate from the established edit operations.

use datazen_driver_api::{ConnectionHandle, DatabaseDriver, DriverError};
use datazen_ui_api::native_kv::{KvCollectionPreview, KvHashPage};
use serde_json::{json, Value};

const BUDGET: &str =
    "Redis Hash batch exceeds the browsing limit. Narrow the pattern and try again.";
const INVALID: &str = "Redis returned an invalid Hash batch.";
const BAD_TEXT: &str = "Redis Hash browsing requires valid UTF-8 field names and values.";

fn args(db: u32, key: &str, cursor: u64, pattern: &str) -> Result<Value, &'static str> {
    if pattern.len() > 512 {
        return Err("Redis Hash filter is too long.");
    }
    let mut data = json!({"strict":true,"dbIndex":db,"key":key,"cursor":cursor,"count":16});
    if !pattern.is_empty() {
        data["matchPattern"] = json!(pattern);
    }
    Ok(data)
}

pub(super) async fn scan(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    db: u32,
    key: &str,
    cursor: u64,
    pattern: &str,
) -> Result<KvHashPage, String> {
    let data = driver.execute_command(handle, "hash_scan", args(db, key, cursor, pattern)?).await
        .map_err(|err| match err {
            DriverError::QueryFailed(s)
                if s == "Redis member batch exceeds the browsing limit. Narrow the pattern and try again." => BUDGET,
            DriverError::QueryFailed(s)
                if s == "Redis member browsing requires valid UTF-8 text." => BAD_TEXT,
            DriverError::QueryFailed(s)
                if s == "Redis returned an invalid member scan reply." => INVALID,
            _ => "Redis Hash scan failed. Check the connection, key type and read permissions.",
        })?.data;
    page(data).map_err(str::to_owned)
}

fn page(data: Value) -> Result<KvHashPage, &'static str> {
    let cursor = data.get("cursor").and_then(Value::as_u64).ok_or(INVALID)?;
    let rows = data
        .get("entries")
        .and_then(Value::as_array)
        .ok_or(INVALID)?;
    if rows.len() > 512 {
        return Err(BUDGET);
    }
    let mut budget = 256 * 1024usize;
    let mut retain = |s: &str| {
        budget = budget.checked_sub(s.len()).ok_or(BUDGET)?;
        Ok::<_, &'static str>(s.to_owned())
    };
    let rows = rows
        .iter()
        .map(|row| {
            let field = retain(row.get("field").and_then(Value::as_str).ok_or(INVALID)?)?;
            let value = retain(row.get("value").and_then(Value::as_str).ok_or(INVALID)?)?;
            Ok((field, value))
        })
        .collect::<Result<_, &'static str>>()?;
    Ok(KvHashPage { cursor, rows })
}

fn cell(text: &str) -> String {
    let mut chars = text.chars();
    let mut bounded: String = chars.by_ref().take(128).collect();
    if chars.next().is_some() {
        bounded.push('…');
    }
    bounded
}

pub(super) fn preview(page: &KvHashPage) -> KvCollectionPreview {
    KvCollectionPreview::Hash {
        rows: page
            .rows
            .iter()
            .take(16)
            .map(|(field, value)| (cell(field), cell(value)))
            .collect(),
        partial: page.cursor != 0 || page.rows.len() > 16,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_raw_rows_and_bounded_display_remain_separate() {
        assert_eq!(
            args(2, " hash ", u64::MAX, " a? ").unwrap(),
            json!({"dbIndex":2,"strict":true,"key":" hash ","cursor":u64::MAX,"count":16,"matchPattern":" a? "})
        );
        let long = "界".repeat(2300);
        let page = page(json!({"cursor":u64::MAX,"entries":[
            {"field":"long","value":long.clone()}, {"field":" alpha ","value":" short "}
        ]}))
        .unwrap();
        assert_eq!(page.rows[0].1, long);
        let KvCollectionPreview::Hash { rows, partial } = preview(&page) else {
            panic!()
        };
        assert!(partial);
        assert_eq!(rows[0].1.chars().count(), 129);
        assert!(rows[0].1.ends_with('…'));
        assert_eq!(rows[1], (" alpha ".into(), " short ".into()));
    }

    #[test]
    fn empty_partial_and_malformed_are_distinct() {
        assert_eq!(
            preview(&page(json!({"cursor":1u64,"entries":[]})).unwrap()),
            KvCollectionPreview::Hash {
                rows: vec![],
                partial: true
            }
        );
        assert_eq!(
            preview(
                &page(json!({"cursor":0,"entries":vec![json!({"field":"a","value":"v"});17]}))
                    .unwrap()
            ),
            KvCollectionPreview::Hash {
                rows: vec![("a".into(), "v".into()); 16],
                partial: true
            }
        );
        assert!(page(json!({"cursor":1u64,"entries":[{"field":"field","value":null}]})).is_err());
    }
}
