use super::*;
use serde_json::json;

#[test]
fn structured_conditions_preserve_the_previous_wire_operands() {
    let mut editor: Vec<UiFilterCondition> = serde_json::from_value(json!([
        {"column":"max","operator":"eq","value":i64::MAX},
        {"column":"min","operator":"gte","value":i64::MIN,"connector":"and"},
        {"column":"date","operator":"lt","value":"2027-01-01T08:20:00Z","connector":"or"},
        {"column":"bytes","operator":"eq","value":[0,255]},
        {"column":"in_list","operator":"in","value":["雪",23]},
        {"column":"doc","operator":"jsonContains","value":{"v":null}},
        {"column":"explicit_null","operator":"isNull","value":null},
        {"column":"absent","operator":"isNotEmpty"},
        {"column":"unsigned","operator":"eq","value":u64::MAX},
        {"column":"unsigned_text","operator":"eq","value":"18446744073709551615"},
        {"column":"decimal","operator":"eq","value":0.125},
        {"column":"decimal_text","operator":"eq","value":"1234567890.0000123456789"}
    ]))
    .unwrap();
    editor[6].value = Some(serde_json::Value::Null);
    let previous: Vec<FilterCondition> =
        serde_json::from_value(serde_json::to_value(&editor).unwrap()).unwrap();
    let result = structured_conditions(
        Some(ColumnFilter {
            column: "not_used".into(),
            contains: "unused".into(),
        }),
        editor,
    )
    .unwrap()
    .unwrap();
    let compare = |a: &FilterCondition, b: &FilterCondition| {
        assert_eq!(a.column, b.column);
        assert_eq!(a.operator, b.operator);
        assert_eq!(a.value, b.value);
        assert_eq!(a.connector, b.connector);
    };
    assert_eq!(result.len(), previous.len());
    for (actual, expected) in result.iter().zip(&previous) {
        compare(actual, expected);
    }
    assert_eq!(result[0].value, Value::Integer(i64::MAX));
    assert_eq!(result[1].value, Value::Integer(i64::MIN));
    assert_eq!(
        result[2].value,
        Value::String("2027-01-01T08:20:00Z".into())
    );
    assert_eq!(result[3].value, Value::Bytes(vec![0, 255]));
    assert_eq!(result[4].value, Value::Json(json!(["雪", 23])));
    assert_eq!(result[6].value, Value::Null);
    assert_eq!(result[7].value, Value::Null);
    assert_eq!(result[8].value, Value::Float(u64::MAX as f64));
    assert_eq!(
        result[9].value,
        Value::String("18446744073709551615".into())
    );
    assert_eq!(result[10].value, Value::Float(0.125));
    assert_eq!(
        result[11].value,
        Value::String("1234567890.0000123456789".into())
    );
}

#[test]
fn empty_structured_conditions_keep_the_quick_contains_filter() {
    assert!(structured_conditions(None, vec![]).unwrap().is_none());
    let filter = structured_conditions(
        Some(ColumnFilter {
            column: "name".into(),
            contains: "用户".into(),
        }),
        vec![],
    )
    .unwrap()
    .unwrap();
    assert_eq!(filter.len(), 1);
    assert_eq!(filter[0].column, "name");
    assert_eq!(filter[0].operator, FilterOperator::Contains);
    assert_eq!(filter[0].value, Value::String("用户".into()));
    assert_eq!(filter[0].connector, None);
}

#[test]
fn external_filter_requests_still_reject_unknown_vocabulary() {
    for input in [
        json!({"column":"name","operator":"not-a-filter"}),
        json!({"column":"name","operator":"eq","value":"x","connector":"xor"}),
    ] {
        assert!(serde_json::from_value::<UiFilterCondition>(input.clone()).is_err());
        assert!(serde_json::from_value::<FilterCondition>(input).is_err());
    }
}

#[test]
fn all_22_operators_and_both_connectors_keep_their_wire_identity() {
    use datazen_ui_api::{FilterConnector, DIALECT_FILTER_OPERATORS, SHARED_FILTER_OPERATORS};

    let mut editor = Vec::new();
    for &operator in SHARED_FILTER_OPERATORS
        .iter()
        .chain(DIALECT_FILTER_OPERATORS)
    {
        for connector in [None, Some(FilterConnector::And), Some(FilterConnector::Or)] {
            editor.push(UiFilterCondition {
                column: "col".into(),
                operator,
                value: None,
                connector,
            });
        }
    }
    assert_eq!(editor.len(), 22 * 3);
    let legacy: Vec<FilterCondition> =
        serde_json::from_value(serde_json::to_value(&editor).unwrap()).unwrap();
    let converted = structured_conditions(None, editor).unwrap().unwrap();
    assert_eq!(
        serde_json::to_value(converted).unwrap(),
        serde_json::to_value(legacy).unwrap()
    );
}

#[test]
fn smart_filter_projection_preserves_the_old_condition_wire() {
    use datazen_driver_api::filters::{
        FilterConnector, DIALECT_FILTER_OPERATORS, SHARED_FILTER_OPERATORS,
    };

    let values = [
        Value::Null,
        Value::Json(serde_json::Value::Null),
        Value::Bool(false),
        Value::Integer(i64::MIN),
        Value::Integer(i64::MAX),
        Value::Float(-0.0),
        Value::Float(f64::INFINITY),
        Value::Float(f64::NAN),
        Value::String(String::new()),
        Value::String("123456789012345678901.230000".into()),
        Value::Timestamp("2027-01-01T17:30:00.123456789+05:30".into()),
        Value::Bytes(vec![65, 67]),
        Value::Json(json!([65, 67])),
        Value::Json(json!({
            "max": u64::MAX,
            "marker": {"$datazenType": "bytes", "encoding": "hex", "value": "4143"},
            "nested": [null, "雪", {"exact": "0.0012300000"}]
        })),
    ];
    for &operator in SHARED_FILTER_OPERATORS
        .iter()
        .chain(DIALECT_FILTER_OPERATORS)
    {
        for connector in [None, Some(FilterConnector::And), Some(FilterConnector::Or)] {
            let filters = values
                .iter()
                .cloned()
                .map(|value| FilterCondition {
                    column: "a.b 雪".into(),
                    operator,
                    value,
                    connector,
                })
                .collect::<Vec<_>>();
            let old: Vec<UiFilterCondition> =
                serde_json::from_value(serde_json::to_value(&filters).unwrap()).unwrap();
            let new = into_ui_conditions(filters).unwrap();
            assert_eq!(new, old);
            assert_eq!(
                serde_json::to_string(&new).unwrap(),
                serde_json::to_string(&old).unwrap()
            );
            assert!(new[0].value.is_none() && new[1].value.is_none());
            assert_eq!(
                new[12].value, new[11].value,
                "legacy operands retain one JSON spelling"
            );
            assert_eq!(
                new[13].value.as_ref().unwrap()["max"].as_u64(),
                Some(u64::MAX)
            );
        }
    }
}

#[test]
fn smart_filter_projection_keeps_the_original_text_allocations() {
    let column = "customer name 雪".to_owned();
    let raw = "2027-01-01T12:00:00.123Z".to_owned();
    let document = json!({"raw": "already owned nested value"});
    let allocations = [
        column.as_ptr() as usize,
        raw.as_ptr() as usize,
        document["raw"].as_str().unwrap().as_ptr() as usize,
    ];
    let mut projected = into_ui_conditions(vec![
        FilterCondition {
            column,
            operator: FilterOperator::Gt,
            value: Value::Timestamp(raw),
            connector: None,
        },
        FilterCondition {
            column: "details".into(),
            operator: FilterOperator::JsonContains,
            value: Value::Json(document),
            connector: None,
        },
    ])
    .unwrap()
    .into_iter();
    let timestamp = projected.next().unwrap();
    let doc = projected.next().unwrap();
    assert_eq!(
        [
            timestamp.column.as_ptr() as usize,
            timestamp.value.as_ref().unwrap().as_str().unwrap().as_ptr() as usize,
            doc.value.as_ref().unwrap()["raw"]
                .as_str()
                .unwrap()
                .as_ptr() as usize,
        ],
        allocations
    );
}
