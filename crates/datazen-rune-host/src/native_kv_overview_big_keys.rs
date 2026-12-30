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
mod tests {
    use super::*;

    #[test]
    fn decodes_and_ranks_the_bounded_driver_sample() {
        let sample = decode(
            2,
            json!({
                "samples": [
                    {"key":"small", "bytes":10, "type":"string", "ttlMs":-1, "missing":false},
                    {"key":"large", "bytes":1024, "type":"hash", "ttlMs":1500, "missing":false}
                ],
                "truncated":true
            }),
        )
        .unwrap();
        assert_eq!(sample.db_index, 2);
        assert!(sample.truncated);
        assert_eq!(sample.rows[0].key, "large");
        assert_eq!(sample.rows[0].key_type.as_deref(), Some("hash"));
        assert_eq!(sample.rows[1].ttl_ms, Some(-1));
    }

    #[test]
    fn rejects_unbounded_or_unsafe_sample_payloads_without_exposing_errors() {
        let too_many = json!({
            "samples": (0..=KV_OVERVIEW_BIG_KEYS_LIMIT)
                .map(|n| json!({"key":format!("k{n}"),"bytes":1}))
                .collect::<Vec<_>>(),
            "truncated":true
        });
        assert!(decode(0, too_many).is_err());
        assert!(decode(
            0,
            json!({"samples":[{"key":"bad\nkey","bytes":1}],"truncated":false})
        )
        .is_err());
        assert!(!format!(
            "{:?}",
            KvOverviewBigKeysStatus::Ready(KvOverviewBigKeys {
                db_index: 0,
                truncated: false,
                rows: vec![KvOverviewBigKey {
                    key: "private-key".into(),
                    bytes: 1,
                    key_type: None,
                    ttl_ms: None,
                    missing: false,
                }],
            })
        )
        .contains("private-key"));
    }
}
