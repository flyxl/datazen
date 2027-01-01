//! Adapt the Native editor's operands without rebuilding a JSON request.

use datazen_driver_api::filters::{FilterCondition, FilterOperator};
use datazen_driver_api::Value;
use datazen_ui_api::{ColumnFilter, FilterCondition as UiFilterCondition};

pub(super) fn structured_conditions(
    quick: Option<ColumnFilter>,
    structured: Vec<UiFilterCondition>,
) -> Result<Option<Vec<FilterCondition>>, String> {
    if structured.is_empty() {
        return Ok(quick.map(|filter| {
            vec![FilterCondition {
                column: filter.column,
                operator: FilterOperator::Contains,
                value: Value::String(filter.contains),
                connector: None,
            }]
        }));
    }

    // The editor's flexible operand retains the legacy untagged value rules.
    // Column strings, operators, and connectors move as their original types.
    structured
        .into_iter()
        .map(|condition| {
            Ok(FilterCondition {
                column: condition.column,
                operator: condition.operator,
                value: condition
                    .value
                    .map(serde_json::from_value)
                    .transpose()
                    .map_err(|error| error.to_string())?
                    .unwrap_or_default(),
                connector: condition.connector,
            })
        })
        .collect::<Result<_, _>>()
        .map(Some)
}

#[cfg(test)]
mod tests {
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
}
