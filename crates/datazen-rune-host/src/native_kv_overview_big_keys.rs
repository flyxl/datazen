//! Bounded, permission-aware Redis big-key sample for the connection overview.
use std::time::Duration;

use datazen_driver_api::{ConnectionHandle, DatabaseDriver};
use datazen_ui_api::native_kv::{
    KvOverviewBigKey, KvOverviewBigKeys, KvOverviewBigKeysStatus, KV_OVERVIEW_BIG_KEYS_LIMIT,
};
use serde::Deserialize;
use serde_json::{json, Value};

use super::call;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MemorySampleReply {
    samples: Vec<MemorySampleRow>,
    truncated: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MemorySampleRow {
    key: String,
    bytes: u64,
    #[serde(rename = "type")]
    key_type: Option<String>,
    ttl_ms: Option<i64>,
    #[serde(default)]
    missing: bool,
}

fn unauthorized(error: &str) -> bool {
    let error = error.to_ascii_lowercase();
    [
        "noperm",
        "no permissions",
        "not authorized",
        "permission denied",
        "forbidden",
    ]
    .iter()
    .any(|pattern| error.contains(pattern))
}

fn decode(db: u32, wire: Value) -> Result<KvOverviewBigKeys, ()> {
    let reply: MemorySampleReply = serde_json::from_value(wire).map_err(|_| ())?;
    if reply.samples.len() > KV_OVERVIEW_BIG_KEYS_LIMIT {
        return Err(());
    }
    let mut rows = Vec::with_capacity(reply.samples.len());
    for sample in reply.samples {
        if sample.key.is_empty()
            || sample.key.len() > 4096
            || sample.key.chars().any(char::is_control)
        {
            return Err(());
        }
        rows.push(KvOverviewBigKey {
            key: sample.key,
            bytes: sample.bytes,
            key_type: sample
                .key_type
                .filter(|kind| kind.len() <= 32 && !kind.chars().any(char::is_control)),
            ttl_ms: sample.ttl_ms.filter(|ttl| *ttl >= -2),
            missing: sample.missing,
        });
    }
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
        call(
            driver,
            handle,
            "memory_sample",
            json!({"dbIndex": db, "limit": KV_OVERVIEW_BIG_KEYS_LIMIT}),
        ),
    )
    .await;
    match reply {
        Ok(Ok(wire)) => decode(db, wire)
            .map(KvOverviewBigKeysStatus::Ready)
            .unwrap_or(KvOverviewBigKeysStatus::Failed),
        Ok(Err(error)) if unauthorized(&error) => KvOverviewBigKeysStatus::Unauthorized,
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
        assert!(unauthorized("NOPERM this user has no permissions"));
        assert!(!unauthorized("Connection reset"));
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
