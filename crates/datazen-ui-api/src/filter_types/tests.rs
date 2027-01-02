use super::*;


fn decode<T: serde::de::DeserializeOwned>(wire: serde_json::Value) -> T {
    serde_json::from_value(wire).unwrap_or_else(|error| panic!("wire decode failed: {error}"))
}

const ALL_OPERATORS: &[FilterOperator] = &[
    FilterOperator::Eq,
    FilterOperator::Ne,
    FilterOperator::Gt,
    FilterOperator::Lt,
    FilterOperator::Gte,
    FilterOperator::Lte,
    FilterOperator::Like,
    FilterOperator::In,
    FilterOperator::IsNull,
    FilterOperator::IsNotNull,
    FilterOperator::NotIn,
    FilterOperator::Between,
    FilterOperator::NotBetween,
    FilterOperator::Contains,
    FilterOperator::NotContains,
    FilterOperator::StartsWith,
    FilterOperator::EndsWith,
    FilterOperator::IsEmpty,
    FilterOperator::IsNotEmpty,
    FilterOperator::Regex,
    FilterOperator::NotRegex,
    FilterOperator::JsonContains,
];

#[test]
fn keeps_the_aggregate_value_and_the_connection_value_the_same_type() {
    let from_connection: crate::connection_types::Value = serde_json::json!({ "nested": [1, 2] });
    let through_aggregate: &crate::Value = &from_connection;
    let back_to_connection: &crate::connection_types::Value = through_aggregate;
    assert_eq!(back_to_connection, &serde_json::json!({ "nested": [1, 2] }));
}

#[test]
fn keeps_filter_condition_the_same_type_through_the_aggregate() {
    let from_file: crate::filter_types::FilterCondition = FilterCondition {
        column: String::from("id"),
        operator: FilterOperator::Eq,
        value: Some(serde_json::json!(1)),
        connector: None,
    };
    let through_aggregate: &crate::FilterCondition = &from_file;
    let back_to_file: &crate::filter_types::FilterCondition = through_aggregate;
    assert_eq!(back_to_file.column, "id");
}

#[test]
fn a_condition_written_against_the_aggregate_is_the_one_the_file_declares() {
    let condition: crate::FilterCondition = FilterCondition {
        column: String::from("id"),
        operator: FilterOperator::Eq,
        value: Some(serde_json::json!(1)),
        connector: None,
    };
    let as_file_type: &crate::filter_types::FilterCondition = &condition;
    assert_eq!(as_file_type.column, "id");
    assert_eq!(as_file_type.operator, FilterOperator::Eq);
    assert_eq!(as_file_type.value, Some(serde_json::json!(1)));
}

#[test]
fn a_condition_value_stays_assignable_to_the_aggregate_value() {
    let condition: crate::FilterCondition = FilterCondition {
        column: String::from("id"),
        operator: FilterOperator::Eq,
        value: Some(serde_json::json!({ "nested": [1, 2] })),
        connector: None,
    };
    let value: Option<crate::Value> = condition.value.clone();
    assert_eq!(value, Some(serde_json::json!({ "nested": [1, 2] })));
}

#[test]
fn the_connector_is_optional_and_only_and_or() {
    let without_connector = FilterCondition {
        column: String::from("id"),
        operator: FilterOperator::Eq,
        value: Some(serde_json::json!(1)),
        connector: None,
    };
    let with_connector = FilterCondition {
        connector: Some(FilterConnector::Or),
        ..without_connector.clone()
    };
    assert_eq!(without_connector.connector, None);
    assert_eq!(with_connector.connector, Some(FilterConnector::Or));
    assert_eq!(
        serde_json::to_value(&without_connector).ok(),
        Some(serde_json::json!({ "column": "id", "operator": "eq", "value": 1 }))
    );
    assert_eq!(
        serde_json::to_value(&with_connector).ok(),
        Some(serde_json::json!({
            "column": "id",
            "operator": "eq",
            "value": 1,
            "connector": "or"
        }))
    );
    assert_eq!(
        decode::<FilterConnector>(serde_json::json!("and")),
        FilterConnector::And
    );
    assert_eq!(
        decode::<FilterConnector>(serde_json::json!("or")),
        FilterConnector::Or
    );
    assert_eq!(FilterConnector::And.as_str(), "and");
    assert_eq!(FilterConnector::Or.as_str(), "or");
    for near_miss in ["AND", "And", "OR", "xor", ""] {
        assert!(
            serde_json::from_value::<FilterConnector>(serde_json::json!(near_miss)).is_err(),
            "near-miss connector literal {near_miss:?} must not parse"
        );
    }
}

#[test]
fn the_operator_lists_are_the_ones_the_rust_enum_declares() {
    let existing: Vec<&str> = EXISTING_FILTER_OPERATORS
        .iter()
        .map(|op| op.as_str())
        .collect();
    assert_eq!(
        existing,
        vec![
            "eq",
            "ne",
            "gt",
            "lt",
            "gte",
            "lte",
            "like",
            "in",
            "isNull",
            "isNotNull"
        ]
    );
    assert_eq!(SHARED_FILTER_OPERATORS.len(), 19);
    let dialect: Vec<&str> = DIALECT_FILTER_OPERATORS
        .iter()
        .map(|op| op.as_str())
        .collect();
    assert_eq!(dialect, vec!["regex", "notRegex", "jsonContains"]);
    assert_eq!(
        SHARED_FILTER_OPERATORS.len() + DIALECT_FILTER_OPERATORS.len(),
        22
    );
    for operator in DIALECT_FILTER_OPERATORS {
        assert!(
            !SHARED_FILTER_OPERATORS.contains(operator),
            "shared and dialect groups overlap on {}",
            operator.as_str()
        );
    }
    for operator in ALL_OPERATORS {
        let shared = SHARED_FILTER_OPERATORS.contains(operator);
        let dialect = DIALECT_FILTER_OPERATORS.contains(operator);
        assert!(
            shared != dialect,
            "{} must sit in exactly one operator group",
            operator.as_str()
        );
    }
}

#[test]
fn as_str_pins_every_operator_literal() {
    let table = [
        (FilterOperator::Eq, "eq"),
        (FilterOperator::Ne, "ne"),
        (FilterOperator::Gt, "gt"),
        (FilterOperator::Lt, "lt"),
        (FilterOperator::Gte, "gte"),
        (FilterOperator::Lte, "lte"),
        (FilterOperator::Like, "like"),
        (FilterOperator::In, "in"),
        (FilterOperator::IsNull, "isNull"),
        (FilterOperator::IsNotNull, "isNotNull"),
        (FilterOperator::NotIn, "notIn"),
        (FilterOperator::Between, "between"),
        (FilterOperator::NotBetween, "notBetween"),
        (FilterOperator::Contains, "contains"),
        (FilterOperator::NotContains, "notContains"),
        (FilterOperator::StartsWith, "startsWith"),
        (FilterOperator::EndsWith, "endsWith"),
        (FilterOperator::IsEmpty, "isEmpty"),
        (FilterOperator::IsNotEmpty, "isNotEmpty"),
        (FilterOperator::Regex, "regex"),
        (FilterOperator::NotRegex, "notRegex"),
        (FilterOperator::JsonContains, "jsonContains"),
    ];
    for (operator, literal) in table {
        assert_eq!(operator.as_str(), literal);
        let parsed: FilterOperator = decode(serde_json::json!(literal));
        assert_eq!(parsed, operator);
        assert_eq!(
            serde_json::to_value(operator).ok(),
            Some(serde_json::json!(literal))
        );
    }
    for near_miss in [
        "Eq",
        "isNulls",
        "notregex",
        "not_regex",
        "json_contains",
        "",
    ] {
        assert!(
            serde_json::from_value::<FilterOperator>(serde_json::json!(near_miss)).is_err(),
            "near-miss operator literal {near_miss:?} must not parse"
        );
    }
}

#[test]
fn as_str_maps_over_the_whole_vocabulary_as_a_closure() {
    let spellings: Vec<&'static str> = ALL_OPERATORS
        .iter()
        .copied()
        .map(FilterOperator::as_str)
        .collect();
    assert_eq!(spellings.len(), 22);
    assert_eq!(spellings.first(), Some(&"eq"));
    assert_eq!(spellings[9], "isNotNull");
    assert_eq!(spellings[18], "isNotEmpty");
    assert_eq!(spellings[19], "regex");
    assert_eq!(spellings[21], "jsonContains");
}

#[test]
fn shared_filter_operators_are_the_existing_ten_then_the_nine_extensions() {
    let shared: Vec<FilterOperator> = SHARED_FILTER_OPERATORS.to_vec();
    let expected: Vec<FilterOperator> = EXISTING_FILTER_OPERATORS
        .iter()
        .copied()
        .chain([
            FilterOperator::NotIn,
            FilterOperator::Between,
            FilterOperator::NotBetween,
            FilterOperator::Contains,
            FilterOperator::NotContains,
            FilterOperator::StartsWith,
            FilterOperator::EndsWith,
            FilterOperator::IsEmpty,
            FilterOperator::IsNotEmpty,
        ])
        .collect();
    assert_eq!(shared, expected);
    assert_eq!(
        SHARED_FILTER_OPERATORS[..EXISTING_FILTER_OPERATORS.len()].to_vec(),
        EXISTING_FILTER_OPERATORS.to_vec()
    );
}

#[test]
fn a_condition_round_trips_both_serialization_states() {
    let full = FilterCondition {
        column: String::from("amount"),
        operator: FilterOperator::Between,
        value: Some(serde_json::json!([1, 10])),
        connector: Some(FilterConnector::Or),
    };
    let full_wire = serde_json::json!({
        "column": "amount",
        "operator": "between",
        "value": [1, 10],
        "connector": "or"
    });
    assert_eq!(serde_json::to_value(&full).ok(), Some(full_wire.clone()));
    assert_eq!(decode::<FilterCondition>(full_wire), full);

    let bare = FilterCondition {
        column: String::from("archived_at"),
        operator: FilterOperator::IsNull,
        value: None,
        connector: None,
    };
    let bare_wire = serde_json::json!({
        "column": "archived_at",
        "operator": "isNull"
    });
    assert_eq!(serde_json::to_value(&bare).ok(), Some(bare_wire.clone()));
    let back: FilterCondition = decode(bare_wire);
    assert_eq!(back, bare);

    let null_valued: FilterCondition = decode(serde_json::json!({
        "column": "id",
        "operator": "eq",
        "value": null
    }));
    assert_eq!(null_valued.value, None);
    assert_eq!(
        serde_json::to_value(&null_valued).ok(),
        Some(serde_json::json!({ "column": "id", "operator": "eq" }))
    );
}


#[test]
fn a_condition_rejects_a_wire_without_its_required_keys() {
    assert!(
        serde_json::from_value::<FilterCondition>(serde_json::json!({
            "operator": "eq", "value": 1
        }))
        .is_err(),
        "a wire without `column` must not decode"
    );
    assert!(
        serde_json::from_value::<FilterCondition>(serde_json::json!({
            "column": "id", "value": 1
        }))
        .is_err(),
        "a wire without `operator` must not decode"
    );
    assert!(
        serde_json::from_value::<FilterCondition>(serde_json::json!({})).is_err(),
        "an empty wire must not decode"
    );
    assert!(
        serde_json::from_value::<FilterCondition>(serde_json::json!({
            "column": "id", "operator": "eq"
        }))
        .is_ok()
    );
}

#[test]
fn the_filter_vocabulary_is_reexported_at_the_crate_root() {
    fn resolves<T>() {}
    resolves::<crate::FilterOperator>();
    resolves::<crate::FilterConnector>();
    assert_eq!(crate::EXISTING_FILTER_OPERATORS.len(), 10);
    assert_eq!(crate::SHARED_FILTER_OPERATORS.len(), 19);
    assert_eq!(
        crate::DIALECT_FILTER_OPERATORS.first().copied(),
        Some(crate::FilterOperator::Regex)
    );
    let condition: crate::FilterCondition = decode(serde_json::json!({
        "column": "id",
        "operator": "notIn",
        "connector": "or"
    }));
    assert_eq!(condition.operator, crate::FilterOperator::NotIn);
    assert_eq!(condition.connector, Some(crate::FilterConnector::Or));
}

#[test]
fn the_operator_vocabulary_is_closed_at_twenty_two_variants() {
    fn variant_index(op: FilterOperator) -> usize {
        match op {
            FilterOperator::Eq => 0,
            FilterOperator::Ne => 1,
            FilterOperator::Gt => 2,
            FilterOperator::Lt => 3,
            FilterOperator::Gte => 4,
            FilterOperator::Lte => 5,
            FilterOperator::Like => 6,
            FilterOperator::In => 7,
            FilterOperator::IsNull => 8,
            FilterOperator::IsNotNull => 9,
            FilterOperator::NotIn => 10,
            FilterOperator::Between => 11,
            FilterOperator::NotBetween => 12,
            FilterOperator::Contains => 13,
            FilterOperator::NotContains => 14,
            FilterOperator::StartsWith => 15,
            FilterOperator::EndsWith => 16,
            FilterOperator::IsEmpty => 17,
            FilterOperator::IsNotEmpty => 18,
            FilterOperator::Regex => 19,
            FilterOperator::NotRegex => 20,
            FilterOperator::JsonContains => 21,
        }
    }
    for (index, operator) in ALL_OPERATORS.iter().enumerate() {
        assert_eq!(variant_index(*operator), index);
    }
    for near_miss in ["ilike", "nlike", "notLike", "inList", "isNullIf"] {
        assert!(
            serde_json::from_value::<FilterOperator>(serde_json::json!(near_miss)).is_err(),
            "near-miss operator literal {near_miss:?} must not parse"
        );
    }
}
