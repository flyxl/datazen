use super::*;
#[test]
fn spool_preserves_variants_and_float_bits() {
    let values = vec![
        None,
        Some(Value::Null),
        Some(Value::Json(serde_json::json!([1, 2]))),
        Some(Value::Json(serde_json::json!("foo"))),
        Some(Value::Json(serde_json::json!(null))),
        Some(Value::Json(serde_json::json!(true))),
        Some(Value::Json(serde_json::json!(123))),
        Some(Value::Bytes(vec![0, 255])),
        Some(Value::Timestamp("2026-09-14".into())),
        Some(Value::String(
            "12345678901234567890.12345678901234567890".into(),
        )),
        Some(Value::Float(f64::NAN)),
        Some(Value::Float(-0.0)),
        Some(Value::Float(f64::INFINITY)),
    ];
    for original in values {
        let encoded = serde_json::to_string(&original.clone().map(SpoolValue::from)).unwrap();
        let decoded: Option<SpoolValue> = serde_json::from_str(&encoded).unwrap();
        let actual = decoded.map(Value::from);
        match (original, actual) {
            (Some(Value::Float(a)), Some(Value::Float(b))) => {
                assert_eq!(a.to_bits(), b.to_bits())
            }
            (a, b) => assert_eq!(format!("{a:?}"), format!("{b:?}")),
        }
    }
}
