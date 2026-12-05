//! Explicit scoped sampling; never scans or fetches raw values.
use std::{collections::BTreeSet, time::Duration};

use datazen_driver_api::{ConnectionHandle, DatabaseDriver};
use datazen_ui_api::native_kv::{
    KvOverviewBigKey, KvOverviewBigKeys, KvOverviewBigKeysSeed, KV_OVERVIEW_BIG_KEYS_LIMIT,
};
use serde::Deserialize;
use serde_json::{json, Value};

use super::call;

const INVALID: &str = "The Redis Big Keys sample is invalid.";
const UNAVAILABLE: &str = "Redis key measurements are unavailable. Check the connection and read permissions.";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ObjectInfo {
    missing: bool,
    #[serde(rename = "type")]
    key_type: Option<String>,
    memory_bytes: Option<u64>,
    ttl_ms: i64,
}

fn decode(key: &str, wire: Value) -> Result<Option<KvOverviewBigKey>, &'static str> {
    let info: ObjectInfo = serde_json::from_value(wire).map_err(|_| INVALID)?;
    let Some(bytes) = info.memory_bytes.filter(|bytes| *bytes > 0) else { return Ok(None) };
    if info.missing || info.ttl_ms == -2 { return Ok(None) }
    Ok(Some(KvOverviewBigKey {
        key: key.to_owned(),
        bytes,
        key_type: info.key_type.filter(|kind| kind.len() <= 32 && !kind.chars().any(char::is_control)),
        ttl_ms: (info.ttl_ms >= -1).then_some(info.ttl_ms),
    }))
}

fn checked_seed(seed: &KvOverviewBigKeysSeed) -> bool {
    if !(1..=KV_OVERVIEW_BIG_KEYS_LIMIT).contains(&seed.keys.len()) {
        return false;
    }
    let mut unique = BTreeSet::new();
    seed.keys.iter().all(|key| !key.is_empty() && key.len() <= 1024
        && !key.chars().any(char::is_control) && unique.insert(key))
}

pub(super) async fn read(
    driver: &dyn DatabaseDriver, handle: &ConnectionHandle, db: u32, seed: &KvOverviewBigKeysSeed,
) -> Result<KvOverviewBigKeys, String> {
    if !checked_seed(seed) { return Err(INVALID.into()) }
    tokio::time::timeout(Duration::from_secs(3), async {
        let mut rows = Vec::new();
        let mut checked = 0;
        for key in &seed.keys {
            // One existing exact object-info operation for one loaded key.
            // No SCAN, DBSIZE, MEMORY SAMPLE, wildcard or key value getter.
            if let Ok(wire) = call(driver, handle, "key_object_info", json!({"dbIndex":db,"key":key})).await {
                let measurement = decode(key, wire)?;
                checked += 1;
                rows.extend(measurement);
            }
        }
        if checked == 0 { return Err(UNAVAILABLE.into()) }
        rows.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.key.cmp(&b.key)));
        Ok(KvOverviewBigKeys { db_index: db, requested: seed.keys.len(), checked, rows })
    }).await.map_err(|_| "Redis Big Keys measurement timed out. Retry to measure again.".to_owned())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seed_is_hard_bounded_and_unique() {
        let seed = |keys: Vec<String>| KvOverviewBigKeysSeed { keys };
        assert!(!checked_seed(&seed(vec!["same".into(), "same".into()])));
        assert!(!checked_seed(&seed(vec!["bad\0".into()])));
        assert!(checked_seed(&seed((0..5).map(|n| n.to_string()).collect())));
        assert!(!checked_seed(&seed((0..6).map(|n| n.to_string()).collect())));
    }

    #[test]
    fn absent_zero_and_disappeared_measurements_do_not_become_rows() {
        for (missing, bytes, ttl) in [(false, None, -1), (false, Some(0), -1),
                                     (true, Some(20), -2), (false, Some(20), -2)] {
            assert!(decode("known", json!({"missing":missing,"memoryBytes":bytes,"ttlMs":ttl})).unwrap().is_none());
        }
        let row = decode("known", json!({"missing":false,"type":"string","memoryBytes":42,"ttlMs":200}))
            .unwrap().unwrap();
        assert_eq!((row.bytes, row.ttl_ms), (42, Some(200)));
        assert!(!format!("{:?}", KvOverviewBigKeysSeed { keys: vec!["private-key".into()] }).contains("private-key"));
    }
}
