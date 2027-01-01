//! Exact, whole SSCAN / ZSCAN batches for browse-only UI state.
use super::{ConnectionHandle, DatabaseDriver};
use datazen_driver_bundle::key_value::{replies, requests as kv};
use datazen_ui_api::native_kv::{KvMemberKind, KvMemberPage, KvMemberRows};
#[cfg(test)]
use serde_json::json;
use serde_json::Value;

#[cfg(test)]
const BUDGET: &str =
    "Redis member batch exceeds the browsing limit. Narrow the pattern and try again.";

pub(super) async fn scan(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    db: u32,
    key: &str,
    kind: KvMemberKind,
    cursor: u64,
    pattern: &str,
) -> Result<KvMemberPage, String> {
    let scan = match kind {
        KvMemberKind::Set => kv::scan_set,
        KvMemberKind::ZSet => kv::scan_sorted_set,
    };
    let data = scan(db, key, cursor, pattern)?
        .execute(driver, handle)
        .await
        .map_err(|err| replies::MEMBERS.failure(err))?
        .data;
    page(kind, data).map_err(str::to_owned)
}

fn page(kind: KvMemberKind, value: Value) -> Result<KvMemberPage, &'static str> {
    let (cursor, rows) = match kind {
        KvMemberKind::Set => {
            let (cursor, rows) = replies::set(&value)?;
            (cursor, KvMemberRows::Set(rows))
        }
        KvMemberKind::ZSet => {
            let (cursor, rows) = replies::sorted_set(&value)?;
            (cursor, KvMemberRows::ZSet(rows))
        }
    };
    Ok(KvMemberPage { cursor, rows })
}

#[cfg(test)]
#[path = "native_kv_members/tests.rs"]
mod tests;
