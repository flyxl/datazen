use super::*;

#[test]
fn identity_is_qualified_and_sqlite_case_is_ascii() {
    let id = |db: &str, schema: Option<&str>, name: &str| Identity {
        database: db.into(),
        schema: schema.map(str::to_owned),
        table: name.into(),
    };
    assert_ne!(
        identity(&id("a.b", None, "表.\"")),
        identity(&id("a", Some("b"), "表.\""))
    );
    assert_ne!(
        identity(&id("a", None, "x")),
        identity(&id("a", Some(""), "x"))
    );
    assert!(column_names(["Id", "ID"].into_iter()).is_none());
    let columns = column_names(["Ä", "ä", "Table.ID"].into_iter()).unwrap();
    assert_eq!(columns["table.id"], "Table.ID");
    assert_eq!(columns["Ä"], "Ä");
    assert_eq!(columns["ä"], "ä");
}
fn fixture() -> (Request, Reply) {
    use crate::native_er_catalog::{Column, ForeignKey, PredictionIndex, Table};
    use crate::native_navigator_objects::Attachment;

    let request = Request {
        attachment: Attachment {
            connection: "test".into(),
            generation: 1,
            attachment_token: "owned".into(),
            engine: "sqlite".into(),
            quote_char: '"',
            default_database: Some("main".into()),
            object_kinds: vec![],
            object_databases: vec!["main".into(), "other".into()],
            database_counts: false,
            relation_reads: true,
            batch_export: false,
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
        },
        epoch: 7,
        database: "main".into(),
        display_schema: "visible label".into(),
        tables: vec!["Parent.Table".into(), "child".into()],
    };
    let relation = |table: &str| Identity {
        database: "main".into(),
        schema: None,
        table: table.into(),
    };
    let table = |name: &str, columns: &[&str], primary: &[&str]| Table {
        relation: relation(name),
        columns: columns
            .iter()
            .map(|n| Column {
                name: (*n).into(),
                sql_type: "INTEGER".into(),
            })
            .collect(),
        primary_keys: primary.iter().map(|n| (*n).into()).collect(),
        foreign_keys: vec![],
        prediction: PredictionMetadata::Complete {
            nullable: columns.iter().map(|n| ((*n).into(), false)).collect(),
            indexes: vec![],
        },
    };
    let mut parent = table("Parent.Table", &["B", "A", "U"], &["A", "B"]);
    let PredictionMetadata::Complete { indexes, .. } = &mut parent.prediction else {
        unreachable!()
    };
    indexes.push(PredictionIndex {
        name: "u".into(),
        unique: true,
        columns: vec!["U".into(), "b".into()],
    });
    let mut child = table("child", &["X", "Y", "Parent_Table_A"], &[]);
    child.foreign_keys.push(ForeignKey {
        target: relation("pArEnT.tAbLe"),
        columns: vec!["x".into(), "y".into()],
        target_columns: vec![None, None],
    });
    child.foreign_keys.push(ForeignKey {
        target: relation("omitted"),
        columns: vec!["Parent_Table_A".into()],
        target_columns: vec![Some("id".into())],
    });
    (
        request.clone(),
        Reply {
            request,
            result: Ok(vec![child, parent]),
        },
    )
}

#[test]
fn verified_snapshot_preserves_order_and_all_declared_source_vetoes() {
    let (current, reply) = fixture();
    let inputs = from_verified_catalog(&current, None, &reply).unwrap();
    let [child, parent] = inputs.as_slice() else {
        panic!("expected full snapshot")
    };
    assert_eq!(parent.primary_key, ["A", "B"]);
    assert_eq!(
        parent
            .columns
            .iter()
            .map(|c| (c.name.as_str(), c.indexed))
            .collect::<Vec<_>>(),
        [("B", true), ("A", false), ("U", true)]
    );
    assert_eq!(
        parent.unique_column_sets,
        [vec!["U".to_owned(), "B".to_owned()]]
    );
    assert_eq!(child.declared_foreign_keys[0].columns, ["X", "Y"]);
    assert_eq!(child.declared_foreign_keys[0].referenced_table, parent.id);
    assert_eq!(
        child.declared_foreign_keys[0].referenced_columns,
        ["A", "B"]
    );
    assert_eq!(child.declared_foreign_keys[1].columns, ["Parent_Table_A"]);
    assert!(child.declared_foreign_keys[1].referenced_columns.is_empty());
    let candidates = super::super::predict_relations(&inputs, &Default::default());
    assert!(!candidates
        .iter()
        .any(|candidate| candidate.from_table == child.id));
}

#[test]
fn rejects_stale_incomplete_missing_duplicate_or_foreign_snapshots() {
    let (current, reply) = fixture();
    let mut stale = reply.clone();
    stale.request.attachment.generation += 1;
    assert!(from_verified_catalog(&current, None, &stale).is_none());
    stale = reply.clone();
    stale.request.epoch += 1;
    assert!(from_verified_catalog(&current, None, &stale).is_none());
    assert!(from_verified_catalog(&current, Some("visible label"), &reply).is_none());
    for mutate in [
        (|r: &mut Reply| r.result.as_mut().unwrap()[0].prediction = PredictionMetadata::Incomplete)
            as fn(&mut Reply),
        |r| r.result.as_mut().unwrap()[0].prediction = PredictionMetadata::Unsupported,
        |r| {
            r.result.as_mut().unwrap().pop();
        },
        |r| {
            let rows = r.result.as_mut().unwrap();
            rows[0] = rows[1].clone();
        },
        |r| r.result.as_mut().unwrap()[0].relation.database = "other".into(),
    ] {
        let mut bad = reply.clone();
        mutate(&mut bad);
        assert!(from_verified_catalog(&current, None, &bad).is_none());
    }
}
