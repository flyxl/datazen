use super::*;

#[test]
fn react_profile_preserves_structured_scope_and_exact_numbers() {
    let saved = SyncSourceFilter(serde_json::json!({
        "filters": [{ "column": "active", "operator": "eq", "value": true }],
        "logic": "or",
        "recordset": {
            "orderBy": "id",
            "start": { "value": 9_007_199_254_740_993_u64, "inclusive": false },
            "limit": 10
        },
    }));
    let native = from_core(Some(saved)).unwrap();
    let serialized = to_core(&native).unwrap().unwrap();
    assert_eq!(
        serialized.0["recordset"]["start"]["value"],
        9_007_199_254_740_993_u64
    );
    assert_eq!(serialized.0["logic"], "or");
    assert_eq!(from_core(Some(serialized)).unwrap(), native);
}
