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
#[path = "native_kv_hash/tests.rs"]
mod tests;
