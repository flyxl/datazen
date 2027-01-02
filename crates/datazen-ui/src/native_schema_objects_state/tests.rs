use super::*;

#[test]
fn the_fold_collects_rows_and_captures_per_kind_errors() {
    let view = SchemaObject {
        kind: "view".into(),
        schema: None,
        name: "v1".into(),
        signature: None,
        target_schema: None,
        target_name: None,
    };
    let name_storage = view.name.as_ptr();
    let function = SchemaObject {
        kind: "function".into(),
        schema: Some("public".into()),
        name: "f1".into(),
        signature: Some("integer, text".into()),
        target_schema: None,
        target_name: None,
    };
    let unknown = SchemaObject {
        kind: "future-kind".into(),
        name: "not-selectable".into(),
        ..view.clone()
    };
    let trigger = SchemaObject {
        kind: "trigger".into(),
        schema: Some("public".into()),
        name: "trg".into(),
        signature: None,
        target_schema: Some("public".into()),
        target_name: Some("orders".into()),
    };
    let sanitized = "Could not read this object catalog.".to_owned();
    let (objects, errors) = dialog_catalog(ObjectCatalog {
        objects: vec![view, unknown, function, trigger],
        errors: vec![
            ("type".into(), sanitized.clone()),
            ("future-kind".into(), "unsupported catalog kind".into()),
            ("sequence".into(), sanitized.clone()),
        ],
    });

    assert_eq!(objects.len(), 3);
    assert_eq!(objects[0].kind, SchemaDiffObjectKindVm::View);
    assert_eq!(objects[0].name, "v1");
    assert_eq!(objects[0].name.as_ptr(), name_storage);
    assert_eq!(objects[0].schema, None);
    assert_eq!(objects[1].kind, SchemaDiffObjectKindVm::Function);
    assert_eq!(objects[1].name, "f1");
    assert_eq!(objects[1].schema.as_deref(), Some("public"));
    assert_eq!(objects[1].signature.as_deref(), Some("integer, text"));
    assert_eq!(objects[2].kind, SchemaDiffObjectKindVm::Trigger);
    assert_eq!(objects[2].target_schema.as_deref(), Some("public"));
    assert_eq!(objects[2].target_name.as_deref(), Some("orders"));
    assert_eq!(
        errors,
        vec![
            (SchemaDiffObjectKindVm::Type, sanitized.clone()),
            (SchemaDiffObjectKindVm::Sequence, sanitized),
        ]
    );
}
