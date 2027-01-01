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

    let mut stale = owner.clone();
    stale.session = stale.session.wrapping_sub(1);
    assert!(adapter
        .start_native_index_change(stale, create(index))
        .unwrap()
        .recv_timeout(timeout)
        .unwrap()
        .is_err());
    assert!(index_columns().is_empty());

    adapter
        .start_native_index_change(owner.clone(), create(index))
        .unwrap()
        .recv_timeout(timeout)
        .unwrap()
        .unwrap();
    assert_eq!(index_columns(), ["note", "user_id"]);

    let drop_index = || Drop { name: index.into() };
    adapter.write_native_safe_mode(true).unwrap();
    assert!(adapter
        .start_native_index_change(owner.clone(), drop_index())
        .unwrap()
        .recv_timeout(timeout)
        .unwrap()
        .is_err());
    assert_eq!(index_columns(), ["note", "user_id"]);
    adapter.write_native_safe_mode(false).unwrap();
    adapter
        .start_native_index_change(owner, drop_index())
        .unwrap()
        .recv_timeout(timeout)
        .unwrap()
        .unwrap();
    assert!(index_columns().is_empty());

    let mut locked = opened_sqlite_adapter(&directory, "readonly.db", true);
    let locked_owner = target(&locked);
    assert!(locked
        .start_native_index_change(locked_owner, create(index))
        .unwrap()
        .recv_timeout(timeout)
        .unwrap()
        .is_err());
    drop(locked);
    drop(adapter);
    std::fs::remove_dir_all(directory).unwrap();
}
