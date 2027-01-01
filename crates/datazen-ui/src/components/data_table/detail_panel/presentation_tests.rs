use super::{DetailPanel, DetailPanelState, OwnedField, OwnedValue};
use rune::TextEdit;
use std::cell::RefCell;

fn field<'a>(raw: u32, name: &'a str, value: OwnedValue<'a>) -> OwnedField<'a> {
    OwnedField {
        raw,
        name,
        declared_type: Some("TEXT"),
        value,
        quick_look: false,
        editable_text: false,
    }
}

#[test]
fn owned_label_projection_runs_only_for_visible_non_null_text_fields() {
    let mut state = DetailPanelState::default();
    state.query = TextEdit::new("show".to_owned());
    let fields = [
        field(0, "show temporal", OwnedValue::Text("raw")),
        field(1, "hidden temporal", OwnedValue::Text("hidden raw")),
        field(2, "show null", OwnedValue::Null),
        field(3, "show local text", OwnedValue::StagedText("draft")),
        field(4, "show staged null", OwnedValue::StagedNull),
        field(5, "show unknown", OwnedValue::Unavailable),
    ];
    let calls = RefCell::new(Vec::new());
    let format = |ordinal, raw: &str| {
        calls.borrow_mut().push((ordinal, raw.to_owned()));
        Some(format!("presented {raw}"))
    };
    let drawer = DetailPanel::<()>::new(&state)
        .open(true)
        .owned_read_only(Some(&fields), 1)
        .owned_display_label(&format)
        .build(false, &mut Vec::new());
    assert!(drawer.is_some());
    // This is the actual renderer's call count, not an estimated allocation
    // count: filtered fields and NULL/unknown values never invoke the plan.
    assert_eq!(
        calls.into_inner(),
        [(0, "raw".to_owned()), (3, "draft".to_owned())]
    );
    assert!(matches!(fields[0].value, OwnedValue::Text("raw")));
    assert!(matches!(fields[3].value, OwnedValue::StagedText("draft")));
}
