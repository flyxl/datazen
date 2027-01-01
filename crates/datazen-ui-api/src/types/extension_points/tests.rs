use super::*;

fn decode<T: serde::de::DeserializeOwned>(wire: serde_json::Value) -> T {
    serde_json::from_value(wire).unwrap_or_else(|error| panic!("wire decode failed: {error}"))
}

fn encode<T: serde::Serialize>(value: &T) -> serde_json::Value {
    serde_json::to_value(value).unwrap_or_else(|error| panic!("wire encode failed: {error}"))
}

#[test]
fn count_strategy_keeps_the_react_literals() {
    let table = [
        (CountStrategy::Exact, "exact"),
        (CountStrategy::Estimated, "estimated"),
        (CountStrategy::Unsupported, "unsupported"),
    ];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
        let parsed: CountStrategy = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
}

#[test]
fn table_preview_alias_preserves_nullable_wire_fields_and_exact_default() {
    use crate::{NativeAppliedTablePlan, NativeTablePlanCount};

    let kind: NativeTablePlanCount = CountStrategy::default();
    assert_eq!(kind, CountStrategy::Exact);
    let mut kinds = std::collections::HashSet::new();
    kinds.insert(kind);
    kinds.insert(CountStrategy::Exact);
    kinds.insert(CountStrategy::Estimated);
    assert_eq!(kinds.len(), 2);

    let preview: NativeAppliedTablePlan = datazen_sql::table_read::TableReadPreviewSql {
        data_sql: "select * from orders".into(),
        count_sql: None,
        exact_count_sql: "select count(*) from orders".into(),
        count_kind: CountStrategy::Unsupported,
    };
    let expected = serde_json::json!({
        "dataSql": "select * from orders",
        "countSql": null,
        "exactCountSql": "select count(*) from orders",
        "countKind": "unsupported",
    });
    assert_eq!(encode(&preview), expected);
    assert_eq!(decode::<NativeAppliedTablePlan>(expected), preview);
}
