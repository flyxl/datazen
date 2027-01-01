use super::*;

#[test]
fn owned_profile_selection_moves_typed_values_and_exact_recordset_provenance() {
    let selection = SourceSelection {
        predicate: Some(serde_json::from_str(r#"{"logic":"or","filters":[{"column":"id","operator":"in","value":["0001",9007199254740993,null]},{"column":"name","operator":"isNull"}]}"#).unwrap()),
        recordset: Some(serde_json::from_str(r#"{"orderBy":null,"start":null,"end":null,"tupleRange":{"columns":["tenant","id"],"start":{"values":["0001",9007199254740993],"inclusive":false},"end":null},"limit":9007199254740993}"#).unwrap()),
    };
    let expected = selection.clone();
    let filter_values = selection.predicate.as_ref().unwrap().filters[0]
        .value
        .as_array()
        .unwrap()
        .as_ptr();
    let range = selection
        .recordset
        .as_ref()
        .unwrap()
        .tuple_range
        .as_ref()
        .unwrap();
    let columns = range.columns.as_ptr();
    let tuple_values = range.start.as_ref().unwrap().values.as_ptr();
    let draft = SourceDraft::load(selection);
    assert_eq!(
        draft.filter.as_ref().unwrap().filters[0]
            .value
            .as_ref()
            .unwrap()
            .as_array()
            .unwrap()
            .as_ptr(),
        filter_values
    );
    assert!(draft.filter.as_ref().unwrap().filters[1].value.is_none());
    let stored = draft
        .stored_recordset
        .as_ref()
        .unwrap()
        .tuple_range
        .as_ref()
        .unwrap();
    assert_eq!(stored.columns.as_ptr(), columns);
    assert_eq!(stored.start.as_ref().unwrap().values.as_ptr(), tuple_values);
    assert_eq!(draft.range.limit_edit.text, "9007199254740993");
    assert_eq!(
        draft.request().unwrap(),
        expected,
        "typed JSON and exact raw integer survive profile hydration"
    );
}

#[test]
fn restored_scalar_keeps_original_type_until_a_visible_value_change() {
    let selection = SourceSelection {
        recordset: Some(serde_json::from_str(r#"{"orderBy":"id","start":{"value":9007199254740993,"inclusive":true},"end":{"value":"0001","inclusive":false},"limit":9223372036854775807}"#).unwrap()),
        predicate: None,
    };
    let expected = selection.clone();
    let mut draft = SourceDraft::load(selection);
    assert_eq!(draft.request().unwrap(), expected);
    assert_eq!(draft.range.limit_edit.text, "9223372036854775807");
    draft
        .range
        .start_edit
        .replace_text("9007199254740994".to_owned());
    let mut expected = expected;
    expected
        .recordset
        .as_mut()
        .unwrap()
        .start
        .as_mut()
        .unwrap()
        .value = Value::String("9007199254740994".into());
    assert_eq!(draft.request().unwrap(), expected);
}
