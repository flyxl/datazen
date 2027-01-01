#[test]
fn only_explicit_unsupported_can_enter_unbound_legacy_mode() {
    use super::*;
    assert!(permits_legacy(Error::Unsupported, false));
    assert!(!permits_legacy(Error::Unsupported, true));
    assert!(!permits_legacy(Error::Unavailable, false));
    assert!(!permits_legacy(Error::Stale, false));
}

#[test]
fn qualified_identity_never_aliases_same_names_or_literal_dots() {
    use super::*;
    let id = |database: &str, schema: &str, table: &str| Identity {
        database: database.into(),
        schema: Some(schema.into()),
        table: table.into(),
    };
    let cards = BTreeMap::from([
        (id("db", "one", "t.name"), "literal"),
        (id("db", "one", "name"), "ordinary"),
    ]);
    assert_eq!(cards.get(&id("db", "one", "t.name")), Some(&"literal"));
    assert_eq!(cards.get(&id("db", "two", "t.name")), None);
    assert_eq!(cards.get(&id("other_db", "one", "t.name")), None);
    assert_eq!(cards.get(&id("db", "one.t", "name")), None);
}

#[test]
fn incomplete_duplicate_and_mixed_scope_payloads_never_mount_partial_metadata() {
    use super::*;
    let attachment = datazen_ui_api::native_navigator_objects::Attachment {
        connection: "synthetic".into(),
        generation: 2,
        attachment_token: "fixture".into(),
        engine: "sqlite".into(),
        quote_char: '"',
        default_database: Some("main".into()),
        object_kinds: vec![],
        object_databases: vec![],
        database_counts: false,
        relation_reads: true,
        batch_export: true,
        file_csv_import: false,
        server_status: false,
        process_list: false,
        terminate_process: false,
        privileges: false,
        grant_options: Vec::new(),
        revoke_table_privilege: false,
        drop_privilege_role: false,
        document_reads: false,
        document_writes: false,
    };
    let request = Request {
        attachment,
        epoch: 7,
        database: "main".into(),
        display_schema: "main".into(),
        tables: vec!["left".into(), "right".into()],
    };
    let row = |name: &str| Table {
        prediction: datazen_ui_api::native_er_catalog::PredictionMetadata::Unsupported,
        relation: Identity {
            database: "main".into(),
            schema: None,
            table: name.into(),
        },
        columns: vec![Column {
            name: "id".into(),
            sql_type: "INTEGER".into(),
        }],
        primary_keys: vec!["id".into()],
        foreign_keys: vec![],
    };
    assert!(complete(&request, vec![row("left")]).is_none());
    assert!(complete(&request, vec![row("left"), row("left")]).is_none());
    let mut foreign = row("right");
    foreign.relation.schema = Some("other".into());
    assert!(complete(&request, vec![row("left"), foreign]).is_none());
    assert!(complete(&request, vec![row("left"), row("right")]).is_some());
}
