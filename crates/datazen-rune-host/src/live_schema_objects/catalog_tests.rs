use super::*;

#[test]
fn normalize_takes_the_kind_from_the_walk_and_survives_the_optionals() {
    let trigger_row = DatabaseObject {
        kind: "trigger".into(),
        schema: Some("dbo".into()),
        name: "trg".into(),
        signature: Some("(integer)".into()),
        target_schema: Some("dbo".into()),
        target_name: Some("orders".into()),
    };
    let name_storage = trigger_row.name.as_ptr();
    let normalized = catalog_object(ObjectKind::Trigger, trigger_row);
    assert_eq!(normalized.kind, "trigger");
    assert_eq!(normalized.name, "trg");
    assert_eq!(normalized.name.as_ptr(), name_storage);
    assert_eq!(normalized.schema.as_deref(), Some("dbo"));
    assert_eq!(normalized.signature.as_deref(), Some("(integer)"));
    assert_eq!(normalized.target_schema.as_deref(), Some("dbo"));
    assert_eq!(normalized.target_name.as_deref(), Some("orders"));

    let odd_row = DatabaseObject {
        kind: "view".into(),
        schema: None,
        name: "v".into(),
        signature: None,
        target_schema: None,
        target_name: None,
    };
    let normalized = catalog_object(ObjectKind::Sequence, odd_row);
    assert_eq!(normalized.kind, "sequence");
    assert_eq!(normalized.name, "v");
    assert_eq!(normalized.schema, None);
    assert_eq!(normalized.signature, None);
    assert_eq!(normalized.target_schema, None);
    assert_eq!(normalized.target_name, None);
}
