//! Strict Hash browse reads, separate from the established edit operations.

use datazen_driver_api::{ConnectionHandle, DatabaseDriver};
use datazen_driver_bundle::key_value::{replies, requests as kv};
use datazen_ui_api::native_kv::{KvCollectionPreview, KvHashPage};
#[cfg(test)]
use serde_json::json;
use serde_json::Value;

pub(super) async fn scan(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    db: u32,
    key: &str,
    cursor: u64,
    pattern: &str,
) -> Result<KvHashPage, String> {
    let data = kv::scan_hash(db, key, cursor, pattern)?
        .execute(driver, handle)
        .await
        .map_err(|err| replies::HASH.failure(err))?
        .data;
    page(data).map_err(str::to_owned)
}

fn page(data: Value) -> Result<KvHashPage, &'static str> {
    let (cursor, rows) = replies::hash(&data)?;
    Ok(KvHashPage { cursor, rows })
}

pub(super) fn preview(page: &KvHashPage) -> KvCollectionPreview {
    use super::collections::{display_cell, DISPLAY_ROWS};
    KvCollectionPreview::Hash {
        rows: page
            .rows
            .iter()
            .take(DISPLAY_ROWS)
            .map(|(field, value)| (display_cell(field), display_cell(value)))
            .collect(),
        partial: page.cursor != 0 || page.rows.len() > DISPLAY_ROWS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_raw_rows_and_bounded_display_remain_separate() {
        assert_eq!(
            kv::scan_hash(2, " hash ", u64::MAX, " a? ")
                .unwrap()
                .into_parts()
                .1,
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
