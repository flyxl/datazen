use super::*;

#[test]
fn process_reply_moves_exact_query_bytes_and_keeps_null_missing_and_numeric_display() {
    let data = serde_json::json!({"processes":[
        {"pid":i64::MAX,"query":" SELECT '雪';\r\n ","durationMs":u64::MAX,"client":null,"user":false,"database":{"nested":[null,1]}},
        {"pid":" 42 ","query":"other","state":"idle"},
        null
    ]});
    let query = data["processes"][0]["query"].as_str().unwrap().as_ptr();
    let result = process_result(data).unwrap();
    assert_eq!(result.columns, PROCESS_COLUMN_NAMES.map(str::to_owned));
    assert_eq!(
        result.rows[0],
        [
            "9223372036854775807",
            "false",
            r#"{"nested":[null,1]}"#,
            "",
            "",
            " SELECT '雪';\r\n ",
            "18446744073709551615"
        ]
    );
    assert_eq!(
        result.rows[0][5].as_ptr(),
        query,
        "move the actual JSON-owned string"
    );
    assert_eq!(result.rows[2], vec![String::new(); 7]);
    let mut vm = ProcessListViewVm {
        result: Some(result),
        highlighted_row: Some(0),
        ..Default::default()
    };
    assert_eq!(vm.highlighted_pid(), Some(i64::MAX));
    vm.highlighted_row = Some(1);
    assert_eq!(vm.highlighted_pid(), Some(42));
    vm.highlighted_row = Some(2);
    assert_eq!(vm.highlighted_pid(), None);
    vm.highlighted_row = Some(99);
    assert_eq!(vm.highlighted_pid(), None);
}

#[test]
fn process_list_envelope_rejects_absent_or_nonarray_payloads() {
    for response in [
        Value::Null,
        serde_json::json!([]),
        serde_json::json!({}),
        serde_json::json!({"processes":false}),
    ] {
        assert!(process_result(response).is_none());
    }
    let empty = process_result(serde_json::json!({"processes":[]})).unwrap();
    assert!(empty.rows.is_empty());
    assert_eq!(empty.columns, PROCESS_COLUMN_NAMES.map(str::to_owned));
}
