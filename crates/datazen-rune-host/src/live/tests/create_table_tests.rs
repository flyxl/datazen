use datazen_ui_api::ports::{QueryPort, SchemaPort};
use super::*;
use datazen_ui_api::native_create_table::{Column, Index, Request};
use datazen_driver_api::StatementRisk;

#[test]
fn preview_create_table_checks_live_scope_and_leaves_sqlite_unchanged() {
    let root = temp_dir("create-table-preview");
    let mut adapter = opened_adapter(&root);
    let request = Request {
        target: adapter.native_query_tool_target().unwrap(),
        schema: None,
        table: "customer_notes".into(),
        indexes: vec![Index {
            name: "customer_notes_id_idx".into(),
            columns: vec!["id".into()],
            unique: true,
            method: None,
        }],
        columns: vec![Column {
            id: "editor-draft-opaque-id".into(),
            name: "  id  ".into(),
            data_type: "INTEGER".into(),
            nullable: false,
            default_value: None,
            comment: None,
            is_primary_key: true,
            is_auto_increment: false,
            is_unique: false,
        }],
    };
    let source = root.join("live.db");
    let before = std::fs::read(&source).unwrap();
    let receive = |adapter: &mut LiveAdapter, request| {
        adapter
            .preview_native_create_table(request)
            .unwrap()
            .recv_timeout(Duration::from_secs(10))
            .unwrap()
    };
    let mut other = request.clone();
    other.target.current.database = "other".into();
    assert!(receive(&mut adapter, other).is_err());

    let mut stale = request.clone();
    stale.target.live_generation = stale.target.live_generation.wrapping_add(1);
    assert!(receive(&mut adapter, stale).is_err());

    let mut unknown_schema = request.clone();
    unknown_schema.schema = Some("foreign".into());
    assert!(receive(&mut adapter, unknown_schema).is_err());

    let mut invalid_index = request.clone();
    invalid_index.indexes[0].columns = vec!["missing".into()];
    assert!(receive(&mut adapter, invalid_index).is_err());

    let preview = receive(&mut adapter, request.clone()).unwrap();
    assert_eq!(preview.statements.len(), 2);
    let isolated = rusqlite::Connection::open_in_memory().unwrap();
    for statement in &preview.statements {
        assert_eq!(statement.risk, StatementRisk::Additive);
        assert!(!statement.summary.is_empty());
        isolated.execute_batch(&statement.sql).unwrap();
    }
    let primary_key: i64 = isolated
        .query_row(
            "SELECT pk FROM pragma_table_info('customer_notes') WHERE name = 'id'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(primary_key, 1);
    let index_column: String = isolated
        .query_row(
            "SELECT name FROM pragma_index_info('customer_notes_id_idx')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(index_column, "id");
    assert_eq!(std::fs::read(&source).unwrap(), before);
    for tamper in [
        {
            let mut changed = preview.clone();
            changed.statements[0].sql.push_str(" -- changed");
            changed
        },
        {
            let mut changed = preview.clone();
            changed.statements[0].risk = StatementRisk::Destructive;
            changed
        },
        {
            let mut changed = preview.clone();
            changed.statements.swap(0, 1);
            changed
        },
        {
            let mut changed = preview.clone();
            changed.warnings.push("changed warning".into());
            changed
        },
    ] {
        let error = adapter
            .submit_native_create_table(request.clone(), tamper)
            .unwrap()
            .recv_timeout(Duration::from_secs(10))
            .unwrap()
            .unwrap_err();
        assert_eq!(error, "The table plan changed. Review the SQL again.");
        assert_eq!(std::fs::read(&source).unwrap(), before);
    }
    // Display descriptions do not authorize SQL; the reviewed statement
    // order, exact SQL, risk and warnings remain the execution identity.
    let mut reviewed = preview;
    reviewed.statements[0].summary = "Create table (localized label)".into();
    adapter
        .submit_native_create_table(request.clone(), reviewed)
        .unwrap()
        .recv_timeout(Duration::from_secs(10))
        .unwrap()
        .unwrap();
    let db = rusqlite::Connection::open(&source).unwrap();
    assert_eq!(
        db.query_row(
            "SELECT name FROM pragma_index_info('customer_notes_id_idx')",
            [],
            |row| row.get::<_, String>(0)
        )
        .unwrap(),
        "id"
    );

    let mut conflict = request;
    conflict.table = "should_roll_back".into();
    let reviewed = receive(&mut adapter, conflict.clone()).unwrap();
    assert!(adapter
        .submit_native_create_table(conflict, reviewed)
        .unwrap()
        .recv_timeout(Duration::from_secs(10))
        .unwrap()
        .is_err());
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name = 'should_roll_back'",
            [],
            |row| row.get::<_, u32>(0)
        )
        .unwrap(),
        0
    );
    drop(db);
    drop(adapter);
    std::fs::remove_dir_all(root).unwrap();
}
