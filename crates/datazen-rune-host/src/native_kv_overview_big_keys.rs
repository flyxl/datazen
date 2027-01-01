//! Bounded, permission-aware Redis big-key sample for the connection overview.
use datazen_driver_bundle::key_value::{
    inspection::{memory_sample, sample_permission_denied},
    requests as kv,
};
use std::time::Duration;

use datazen_driver_api::{ConnectionHandle, DatabaseDriver};
use datazen_ui_api::native_kv::{
    KvOverviewBigKey, KvOverviewBigKeys, KvOverviewBigKeysStatus, KV_OVERVIEW_BIG_KEYS_LIMIT,
};
#[cfg(test)]
use serde_json::json;
use serde_json::Value;

fn decode(db: u32, wire: Value) -> Result<KvOverviewBigKeys, ()> {
    let reply = memory_sample(wire, KV_OVERVIEW_BIG_KEYS_LIMIT).ok_or(())?;
    let mut rows: Vec<_> = reply
        .samples
        .into_iter()
        .map(|sample| KvOverviewBigKey {
            key: sample.key,
            bytes: sample.bytes,
            key_type: sample.key_type,
            ttl_ms: sample.ttl_ms,
            missing: sample.missing,
        })
        .collect();
    rows.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.key.cmp(&b.key)));
    Ok(KvOverviewBigKeys {
        db_index: db,
        truncated: reply.truncated,
        rows,
    })
}

pub(super) async fn read(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    db: u32,
) -> KvOverviewBigKeysStatus {
    let reply = tokio::time::timeout(
        Duration::from_secs(3),
        kv::memory_sample(db, KV_OVERVIEW_BIG_KEYS_LIMIT).execute(driver, handle),
    )
    .await;
    match reply {
        Ok(Ok(reply)) => decode(db, reply.data)
            .map(KvOverviewBigKeysStatus::Ready)
            .unwrap_or(KvOverviewBigKeysStatus::Failed),
        Ok(Err(error)) if sample_permission_denied(&error) => KvOverviewBigKeysStatus::Unauthorized,
        Ok(Err(_)) | Err(_) => KvOverviewBigKeysStatus::Failed,
    }
}

#[cfg(test)]
#[path = "native_kv_overview_big_keys/tests.rs"]
mod tests;
