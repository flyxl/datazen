use super::*;
use crate::AppState;
use serde_json::json;

#[test]
fn command_schema_keeps_driver_property_and_nested_value_identity_in_map_order() {
    let def = WorkflowCommandDefinition {
        id: "borrow-proof".into(),
        name: "Borrow proof".into(),
        description: None,
        input_schema: json!({
            "properties": {
                "sql": {"type": "string", "title": "SQL"},
                "enabled": {"type": "boolean"},
                "filters": {"type": "object", "properties": {"nested": {"enum": ["no clone", "蓝"]}}},
                "targets": {"type": "array"}
            },
            "required": ["sql", "sql", "targets", 17, "not-in-the-schema"]
        }),
        output_schema: None,
        permissions: Vec::new(),
        metadata: WorkflowCommandMetadata {
            category: datazen_ui_api::CommandCategory::Query,
            risk: Some(datazen_ui_api::CommandAccessLevel::Read),
            workflow: true,
            ui: true,
            deprecated: false,
            replaced_by: None,
            requires_connection: true,
            save_dialog: None,
        },
    };
    let source = def.input_schema["properties"].as_object().unwrap();
    let fields: Vec<_> = schema_properties(&def).collect();
    assert_eq!(fields.len(), source.len());
    for (field, (name, original)) in fields.iter().zip(source) {
        assert_eq!(field.name, name);
        assert_eq!(field.name.as_ptr(), name.as_ptr());
        assert!(std::ptr::eq(field.schema, original));
        assert_eq!(field.required, matches!(field.name, "sql" | "targets"));
    }
    assert_eq!(
        Value::Object(default_input(Some(&def))),
        json!({
            "enabled": false, "filters": {}, "sql": "", "targets": [],
        })
    );
}

#[test]
fn command_input_reuses_the_live_text_edit_without_running_the_seed() {
    let mut state = AppState::default();
    let slots = state.workflow_form_slots();
    let mut edit = TextEdit::new("{\"nested\":[\"invalid");
    edit.focused = true;
    (slots.input_edits)(&mut state).insert("step0.raw".into(), edit);
    let original = &(slots.input_edits_read)(&state)["step0.raw"];
    let view = input_edit_view(&state, slots, "step0.raw", || {
        panic!("a retained edit must not serialize a fallback seed")
    });
    assert!(std::ptr::eq(view.as_ref(), original));
    assert_eq!(view.text.as_ptr(), original.text.as_ptr());
    assert!(view.focused);
    let fallback = input_edit_view(&state, slots, "step1.raw", || "[]".into());
    assert_eq!(fallback.text, "[]");
    assert!(!(slots.input_edits_read)(&state).contains_key("step1.raw"));
}
