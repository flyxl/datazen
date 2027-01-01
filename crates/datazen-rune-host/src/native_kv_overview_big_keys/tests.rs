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
