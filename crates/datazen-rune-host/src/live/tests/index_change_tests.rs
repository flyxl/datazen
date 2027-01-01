use datazen_ui_api::ports::{PreferencesPort, SchemaPort};
use super::*;

fn target(adapter: &LiveAdapter) -> datazen_ui_api::NativeStructureTarget {
    let session = adapter.session.lock().unwrap();
    let relation = session.table_targets.resolve("orders").unwrap();
    let schema = session
        .table_targets
        .ordinary_structure_schema("orders", &relation)
        .unwrap();
    datazen_ui_api::NativeStructureTarget {
        connection: "live".into(),
        session: session.generation,
        database: relation.database,
        schema,
        table: "orders".into(),
    }
}

#[test]
fn index_change_executes_on_the_live_table_and_enforces_permissions() {
    use datazen_ui_api::NativeIndexChange::{Create, Drop};

    let directory = temp_dir("index-change");
    let mut adapter = opened_adapter(&directory);
    let owner = target(&adapter);
    let create = |name: &str| Create {
        name: name.into(),
        columns: vec!["note".into(), "user_id".into()],
        unique: false,
        method: "btree".into(),
    };
    let index = "qa_note_user";
    let timeout = Duration::from_secs(10);
    let index_columns = || {
        let db = rusqlite::Connection::open(directory.join("live.db")).unwrap();
        let mut query = db.prepare("PRAGMA index_info('qa_note_user')").unwrap();
        query
            .query_map([], |row| row.get::<_, String>(2))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    };

    let source = directory.join("live.db");
    let before = std::fs::read(&source).unwrap();
    let capabilities = adapter
        .review_native_index(owner.clone(), None).unwrap().recv_timeout(timeout).unwrap().unwrap();
    assert!(capabilities.capabilities.create_index && capabilities.capabilities.drop_index);
    assert!(capabilities.reviewed.is_none());
    let review = |adapter: &mut LiveAdapter, target, change| {
        adapter.review_native_index(target, Some(change)).unwrap().recv_timeout(timeout).unwrap()
    };
    let mut stale = owner.clone();
    stale.session = stale.session.wrapping_sub(1);
    assert!(review(&mut adapter, stale.clone(), create(index)).is_err());
    let reviewed = review(&mut adapter, owner.clone(), create(index)).unwrap().reviewed.unwrap();
    assert_eq!(reviewed.target, owner);
    assert_eq!(reviewed.change, create(index));
    assert!(!reviewed.proof.is_empty());
    assert_eq!(reviewed.plan.statements.len(), 1);
    let statement = &reviewed.plan.statements[0];
    assert_eq!(statement.risk, datazen_driver_api::StatementRisk::Additive);
    assert!(statement.sql.contains("qa_note_user"));
    assert!(statement.sql.contains("note"));
    assert!(statement.sql.contains("user_id"));
    assert_eq!(std::fs::read(&source).unwrap(), before);
    assert!(index_columns().is_empty());

    let reject = |adapter: &mut LiveAdapter, target, change, proof| {
        assert!(adapter.start_native_index_change(target, change, proof)
            .unwrap().recv_timeout(timeout).unwrap().is_err());
    };
    reject(&mut adapter, stale, create(index), Some(reviewed.clone()));
    reject(&mut adapter, owner.clone(), create(index), None);
    reject(&mut adapter, owner.clone(), create("other_name"), Some(reviewed.clone()));
    for invalid in [
        { let mut proof = reviewed.clone(); proof.revision = proof.revision.wrapping_add(1); proof },
        { let mut proof = reviewed.clone(); proof.plan.statements[0].sql.push_str(" -- changed"); proof },
        { let mut proof = reviewed.clone(); proof.plan.statements[0].risk = datazen_driver_api::StatementRisk::Destructive; proof },
        { let mut proof = reviewed.clone(); proof.plan.warnings.push("changed".into()); proof },
        { let mut proof = reviewed.clone(); proof.proof.push_str("changed"); proof },
        { let mut proof = reviewed.clone(); proof.target.table = "other".into(); proof },
    ] {
        reject(&mut adapter, owner.clone(), create(index), Some(invalid));
    }
    // Even when the supplied draft and plan match the actual alternative
    // review, the opaque proof from a different reviewed execution is invalid.
    let mut forged = review(&mut adapter, owner.clone(), create("other_name")).unwrap().reviewed.unwrap();
    forged.proof = reviewed.proof.clone();
    reject(&mut adapter, owner.clone(), create("other_name"), Some(forged));
    assert_eq!(std::fs::read(&source).unwrap(), before);
    assert!(index_columns().is_empty());

    let mut reviewed = reviewed;
    reviewed.plan.statements[0].summary = "Localized display summary".into();
    adapter
        .start_native_index_change(owner.clone(), create(index), Some(reviewed))
        .unwrap()
        .recv_timeout(timeout)
        .unwrap()
        .unwrap();
    assert_eq!(index_columns(), ["note", "user_id"]);
    let duplicate = review(&mut adapter, owner.clone(), create(index)).unwrap().reviewed.unwrap();
    // Preserve the existing explicit submit/retry behavior for externally
    // conflicting names: preview is read-only, fresh submission refuses it.
    reject(&mut adapter, owner.clone(), create(index), Some(duplicate));
    assert_eq!(index_columns(), ["note", "user_id"]);

    let drop_index = || Drop { name: index.into() };
    adapter.write_native_safe_mode(true).unwrap();
    assert!(adapter
        .start_native_index_change(owner.clone(), drop_index(), None)
        .unwrap()
        .recv_timeout(timeout)
        .unwrap()
        .is_err());
    assert_eq!(index_columns(), ["note", "user_id"]);
    adapter.write_native_safe_mode(false).unwrap();
    adapter
        .start_native_index_change(owner, drop_index(), None)
        .unwrap()
        .recv_timeout(timeout)
        .unwrap()
        .unwrap();
    assert!(index_columns().is_empty());

    let mut locked = opened_sqlite_adapter(&directory, "readonly.db", true);
    let locked_owner = target(&locked);
    assert!(review(&mut locked, locked_owner.clone(), create(index)).is_err());
    assert!(locked
        .start_native_index_change(locked_owner, create(index), None)
        .unwrap()
        .recv_timeout(timeout)
        .unwrap()
        .is_err());
    drop(locked);
    drop(adapter);
    std::fs::remove_dir_all(directory).unwrap();
}
