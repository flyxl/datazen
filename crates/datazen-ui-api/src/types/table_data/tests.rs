use super::*;

fn decode<T: serde::de::DeserializeOwned>(wire: serde_json::Value) -> T {
    serde_json::from_value(wire).unwrap_or_else(|error| panic!("wire decode failed: {error}"))
}

fn encode<T: serde::Serialize>(value: &T) -> serde_json::Value {
    serde_json::to_value(value).unwrap_or_else(|error| panic!("wire encode failed: {error}"))
}

#[test]
fn a_table_read_pins_its_two_state_row_count_and_paging() {
    let result = TableDataResult {
        columns: vec![ColumnSchema {
            name: "id".into(),
            data_type: "integer".into(),
            nullable: false,
            default_value: None,
            is_primary_key: None,
            is_auto_increment: None,
            comment: None,
        }],
        rows: vec![vec![Some(serde_json::json!(1)), None]],
        total_rows: None,
        total_rows_kind: None,
        page: 0,
        page_size: 50,
        paging: None,
    };
    let wire = encode(&result);
    // `?: T | null` legs keep explicit nulls — the response carries the
    // keys even when it carries no fresh count.
    assert_eq!(wire["totalRows"], serde_json::Value::Null);
    assert_eq!(wire["totalRowsKind"], serde_json::Value::Null);
    assert_eq!(wire["paging"], serde_json::Value::Null);
    let back: TableDataResult = decode(wire);
    assert_eq!(back, result);

    // The fresh-count spelling: `estimated`, with a paging decision.
    let fresh = TableDataResult {
        total_rows: Some(1_234_567),
        total_rows_kind: Some(CountStrategy::Estimated),
        paging: None,
        ..result
    };
    let wire = encode(&fresh);
    assert_eq!(wire["totalRows"], 1_234_567);
    assert_eq!(wire["totalRowsKind"], "estimated");
    // The offset-default story: an OLD backend payload (no keys at
    // all) still decodes — the caller keeps its own values.
    let legacy: TableDataResult = decode(serde_json::json!({
        "columns": [],
        "rows": [],
        "page": 3,
        "pageSize": 25
    }));
    assert_eq!(legacy.total_rows, None);
    assert_eq!(legacy.total_rows_kind, None);
    assert_eq!(legacy.paging, None);
    assert_eq!(legacy.page, 3);
}

#[test]
fn a_sort_condition_pins_its_two_fields() {
    let condition = SortCondition {
        column: "id".into(),
        descending: true,
    };
    assert_eq!(
        encode(&condition),
        serde_json::json!({ "column": "id", "descending": true })
    );
    let back: SortCondition = decode(encode(&condition));
    assert_eq!(back, condition);
}

#[test]
fn the_key_value_shapes_round_trip() {
    let scan = KeyScanResult {
        cursor: 42,
        keys: vec![KeyEntry {
            key: "user:1".into(),
            key_type: "hash".into(),
            ttl: -1,
            size: 128,
            preview: "{name: \"…\"}".into(),
        }],
        db_size: 10_000,
    };
    let wire = encode(&scan);
    assert_eq!(wire["cursor"], 42);
    assert_eq!(wire["keys"][0]["keyType"], "hash");
    assert_eq!(wire["keys"][0]["ttl"], -1);
    assert_eq!(wire["dbSize"], 10_000);
    let back: KeyScanResult = decode(wire);
    assert_eq!(back, scan);

    let detail = KeyDetail {
        key: "user:1".into(),
        key_type: "hash".into(),
        ttl: 300,
        value: serde_json::json!({ "name": "Ada", "roles": ["admin"] }),
    };
    let wire = encode(&detail);
    assert_eq!(wire["value"]["roles"][0], "admin");
    let back: KeyDetail = decode(wire);
    assert_eq!(back, detail);
}
