use super::*;
use serde_json::Value;

#[test]
fn local_document_inspection_keeps_exact_values_and_refuses_ambiguous_decoded_keys() {
    for raw in [
        r#"{"known":[null,true,false,-9223372036854775808,18446744073709551615,1.25,{"unique":"escaped\ntext"}]}"#,
        r#"[{"a":1},{"a":2}]"#,
        r#"{"a":{"a":[1,2,3]},"b":null}"#,
        r#"{"😀":"unicode","a":{}}"#,
    ] {
        let UniqueJson(actual) = serde_json::from_str(raw).unwrap();
        assert_eq!(actual, serde_json::from_str::<Value>(raw).unwrap());
    }
    for ambiguous in [
        r#"{"a":1,"a":2}"#,
        r#"{"a":1,"\u0061":2}"#,
        r#"{"outer":[{"a":1,"a":1}]}"#,
        r#"{"visible":true,"visible":false,"nested":{}}"#,
        r#"{"duplicate":null,"duplicate":[}"#,
    ] {
        assert!(
            serde_json::from_str::<UniqueJson>(ambiguous).is_err(),
            "must reject {ambiguous}"
        );
    }
    for invalid in [r#"{"n":1e400}"#, r#"{"a":1}{}"#, "[", "null null"] {
        assert!(
            serde_json::from_str::<UniqueJson>(invalid).is_err(),
            "must reject {invalid}"
        );
    }
}
