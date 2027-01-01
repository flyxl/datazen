use super::*;

fn view(schema: Option<&str>, name: &str) -> DatabaseObject {
    DatabaseObject {
        kind: ObjectKind::View.as_str().into(),
        schema: schema.map(str::to_owned),
        name: name.into(),
        signature: None,
        target_schema: None,
        target_name: None,
    }
}

#[test]
fn target_id_roundtrips_through_the_wire_form() {
    let target = view(Some("public"), "users");
    let id = encode_target_id(&target).expect("id encodes");
    assert!(id.starts_with("obj-"), "{id}");
    assert!(id.len() <= 512);
    assert_eq!(decode_target_id(&id).as_ref(), Some(&target));
}

#[test]
fn target_id_rejects_foreign_and_malformed_input() {
    assert!(decode_target_id("not-an-id").is_none());
    assert!(decode_target_id("obj-").is_none());
    assert!(decode_target_id("obj-zz").is_none());
    assert!(decode_target_id("obj-0011zz").is_none());
    // 合法十六进制但不是 JSON：同样读不出目标。
    assert!(decode_target_id("obj-deadbeef").is_none());
}

#[test]
fn evidence_records_both_the_enumerable_and_readable_forms() {
    let targets = vec![
        table_target("public.users", Some("public")),
        view(None, "v"),
    ];
    let mut evidence = vec!["planTables:users".into()];
    record_target_objects(&mut evidence, &targets);

    assert_eq!(target_ids_from_evidence(&evidence).len(), 2);
    assert_eq!(targets_from_evidence(&evidence).as_ref(), Some(&targets));
    // 既有证据（planTables）不受影响。
    assert!(evidence[0].starts_with("planTables:"));
}

#[test]
fn table_target_strips_the_qualifier_to_the_relation_name() {
    let target = table_target("public.users", Some("public"));
    assert_eq!(target.name, "users");
    assert_eq!(target.kind, ObjectKind::Table.as_str());
    assert_eq!(target.schema.as_deref(), Some("public"));

    let bare = table_target(" users ", None);
    assert_eq!(bare.name, "users");
    assert!(bare.schema.is_none());
}
