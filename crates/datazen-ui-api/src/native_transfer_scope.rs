//! Structured, read-only source selection for native Data Transfer.
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::FilterConnector;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SourceSelection {
    pub predicate: Option<Predicate>,
    pub recordset: Option<Recordset>,
}

impl SourceSelection {
    pub fn has_selection(&self) -> bool {
        self.predicate.is_some() || self.recordset.is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Predicate {
    #[serde(default)]
    pub logic: FilterConnector,
    #[serde(default)]
    pub filters: Vec<Condition>,
}

pub type Condition = datazen_sql::filters::Condition<Value>;

// Preserve the native/profile full wire shape (absent optional fields are
// written as null); the shared compact migration contract omits them.
pub type Recordset = datazen_sql::recordset::Recordset<Value, true>;
pub type Bound = datazen_sql::recordset::RecordsetBound<Value>;
pub type TupleRange = datazen_sql::recordset::RecordsetTupleRange<Value, true>;
pub type TupleBound = datazen_sql::recordset::RecordsetTupleBound<Value>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SourceSelectionReview {
    pub estimated_rows: Option<u64>,
    /// Driver placeholders retain their shape; the bound values stay private.
    pub predicate: Option<String>,
    pub recordset: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_condition_keeps_legacy_wire_and_is_the_shared_nominal_type() {
        mod legacy {
            use super::*;
            use crate::FilterOperator;
            #[derive(Debug, Serialize, Deserialize)]
            #[serde(rename_all = "camelCase", deny_unknown_fields)]
            pub struct Condition {
                pub column: String,
                pub operator: FilterOperator,
                #[serde(default)]
                pub value: Value,
            }
        }
        for text in [
            r#"{"column":"id","operator":"eq","value":9007199254740993}"#,
            r#"{"column":"name","operator":"isNull"}"#,
            r#"{"column":"id","operator":"in","value":["0001",9007199254740993,null]}"#,
            r#"{"column":"body","operator":"eq","value":{"$binary":"AA=="}}"#,
            r#"{"column":"id","operator":"eq","value":null,"unexpected":true}"#,
            r#"{"column":"id","operator":"unknown"}"#,
            r#"{"column":"id"}"#,
            r#"null"#,
            r#"[]"#,
        ] {
            let legacy = serde_json::from_str::<legacy::Condition>(text)
                .map(|condition| serde_json::to_string(&condition).unwrap())
                .map_err(|error| error.to_string());
            let canonical = serde_json::from_str::<Condition>(text)
                .map(|condition| {
                    let same_type: datazen_sql::filters::Condition<Value> =
                        condition;
                    serde_json::to_string(&same_type).unwrap()
                })
                .map_err(|error| error.to_string());
            assert_eq!(canonical, legacy, "{text}");
        }
    }

    #[test]
    fn full_and_compact_recordsets_preserve_both_public_wire_contracts() {
        for (input, full, compact) in [
            (
                r#"{}"#,
                r#"{"orderBy":null,"start":null,"end":null,"tupleRange":null,"limit":null}"#,
                r#"{}"#,
            ),
            (
                r#"{"orderBy":null,"start":null,"end":null,"tupleRange":null,"limit":null}"#,
                r#"{"orderBy":null,"start":null,"end":null,"tupleRange":null,"limit":null}"#,
                r#"{}"#,
            ),
            (
                r#"{"orderBy":"id","start":{"value":9007199254740993,"inclusive":false},"limit":18446744073709551615}"#,
                r#"{"orderBy":"id","start":{"value":9007199254740993,"inclusive":false},"end":null,"tupleRange":null,"limit":18446744073709551615}"#,
                r#"{"orderBy":"id","start":{"value":9007199254740993,"inclusive":false},"limit":18446744073709551615}"#,
            ),
            (
                r#"{"tupleRange":{"columns":["tenant","id"],"start":{"values":["0001",9007199254740993]}},"limit":10}"#,
                r#"{"orderBy":null,"start":null,"end":null,"tupleRange":{"columns":["tenant","id"],"start":{"values":["0001",9007199254740993],"inclusive":true},"end":null},"limit":10}"#,
                r#"{"tupleRange":{"columns":["tenant","id"],"start":{"values":["0001",9007199254740993],"inclusive":true}},"limit":10}"#,
            ),
            (
                r#"{"tupleRange":{"columns":["tenant","id"],"start":null,"end":{"values":["x",9007199254740993],"inclusive":false}}}"#,
                r#"{"orderBy":null,"start":null,"end":null,"tupleRange":{"columns":["tenant","id"],"start":null,"end":{"values":["x",9007199254740993],"inclusive":false}},"limit":null}"#,
                r#"{"tupleRange":{"columns":["tenant","id"],"end":{"values":["x",9007199254740993],"inclusive":false}}}"#,
            ),
        ] {
            let selection: Recordset = serde_json::from_str(input).unwrap();
            assert_eq!(serde_json::to_string(&selection).unwrap(), full);
            let kernel = selection.clone().with_wire::<false>();
            assert_eq!(serde_json::to_string(&kernel).unwrap(), compact);
            let decoded: datazen_sql::recordset::Recordset<Value, false> =
                serde_json::from_str(compact).unwrap();
            assert_eq!(decoded, kernel);
            assert_eq!(kernel.with_wire::<true>(), selection);
        }
    }

    #[test]
    fn both_modes_reject_unknown_fields_and_keep_default_inclusive() {
        type Compact = datazen_sql::recordset::Recordset<Value, false>;
        for input in [
            r#"{"unknown":true}"#,
            r#"{"start":{"value":1,"unknown":true}}"#,
            r#"{"tupleRange":{"columns":["id"],"unknown":true}}"#,
            r#"{"tupleRange":{"columns":["id"],"start":{"values":[1],"unknown":true}}}"#,
        ] {
            assert!(serde_json::from_str::<Recordset>(input).is_err());
            assert!(serde_json::from_str::<Compact>(input).is_err());
        }
        let scalar: Recordset = serde_json::from_str(r#"{"start":{"value":"001"}}"#).unwrap();
        assert!(scalar.start.as_ref().unwrap().inclusive);
        assert!(scalar.with_wire::<false>().start.unwrap().inclusive);
        assert_eq!(
            serde_json::to_string(&Recordset::default()).unwrap(),
            r#"{"orderBy":null,"start":null,"end":null,"tupleRange":null,"limit":null}"#
        );
        assert_eq!(serde_json::to_string(&Compact::default()).unwrap(), "{}");
    }

    #[test]
    fn changing_wire_mode_moves_the_same_allocations_and_values() {
        let source = Recordset {
            order_by: Some("id".to_owned()),
            start: Some(Bound {
                value: Value::from(9_007_199_254_740_993_u64),
                inclusive: false,
            }),
            tuple_range: Some(TupleRange {
                columns: vec!["tenant".to_owned(), "id".to_owned()],
                start: Some(TupleBound {
                    values: vec![
                        Value::String("0001".into()),
                        Value::from(9_007_199_254_740_993_u64),
                    ],
                    inclusive: true,
                }),
                end: None,
            }),
            ..Recordset::default()
        };
        let order_ptr = source.order_by.as_ref().unwrap().as_ptr();
        let columns_ptr = source.tuple_range.as_ref().unwrap().columns.as_ptr();
        let values_ptr = source
            .tuple_range
            .as_ref()
            .unwrap()
            .start
            .as_ref()
            .unwrap()
            .values
            .as_ptr();
        let expected = source.clone();
        let compact = source.with_wire::<false>();
        assert_eq!(compact.order_by.as_ref().unwrap().as_ptr(), order_ptr);
        assert_eq!(
            compact.tuple_range.as_ref().unwrap().columns.as_ptr(),
            columns_ptr
        );
        assert_eq!(
            compact
                .tuple_range
                .as_ref()
                .unwrap()
                .start
                .as_ref()
                .unwrap()
                .values
                .as_ptr(),
            values_ptr
        );
        assert_eq!(compact.with_wire::<true>(), expected);
    }
}
