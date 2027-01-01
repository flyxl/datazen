use super::*;
use crate::live::tests::opened_sqlite_adapter;
use datazen_ui_api::ports::TablePort;
use serde_json::{json, Value};

#[test]
fn named_view_read_and_export_keep_the_same_scoped_snapshot_without_writing_the_store() {
    let root = tempfile::tempdir().unwrap();
    let mut adapter = opened_sqlite_adapter(root.path(), "named-view.db", false);
    let generation = adapter.session.lock().unwrap().generation;
    let target = NativeStructureTarget {
        connection: "live".into(),
        session: generation,
        database: "main".into(),
        schema: "main".into(),
        table: "users".into(),
    };
    let scope = json!({"connectionId":"live","database":"main","schema":"main","table":"users"});
    let record = |id: &str, name: &str, is_default: bool, scope: Value| {
        json!({
            "id":id,"name":name,"scope":scope,
            "filters":[{"column":"id","operator":"eq","value":9007199254740993_i64}],
            "filterLogic":"and","rawWhere":null,
            "sorts":[{"column":"id","descending":true}],
            "visibleColumns":["name"],"columnOrder":["name","id"],
            "isDefault":is_default,"createdAt":"2025-01-01T00:00:00Z","updatedAt":null
        })
    };
    let store = root.path().join("named_views.json");
    let mut other_scope = scope.clone();
    other_scope["table"] = json!("orders");
    let before = serde_json::to_vec_pretty(&json!([
        record("zeta", "Zeta", false, scope.clone()),
        record("foreign", "Foreign", true, other_scope),
        record("alpha", "Alpha", false, scope.clone()),
        record("default", "Default", true, scope)
    ]))
    .unwrap();
    fs::write(&store, &before).unwrap();
    let before_modified = fs::metadata(&store).unwrap().modified().unwrap();
    let mut request = |target: NativeStructureTarget, operation| {
        adapter
            .begin_native_named_views(target, operation)
            .expect("the native toolbar starts")
            .recv_timeout(Duration::from_secs(10))
            .expect("the worker answers")
    };
    let listed = request(target.clone(), NamedViewRequest::List).unwrap();
    assert_eq!(listed.imported, None);
    assert_eq!(
        listed
            .views
            .iter()
            .map(|view| view.id.as_str())
            .collect::<Vec<_>>(),
        ["default", "alpha", "zeta"]
    );
    let exported_path = root.path().join("views-export.json");
    let exported = request(
        target.clone(),
        NamedViewRequest::Export(exported_path.clone()),
    )
    .unwrap();
    assert_eq!(exported.views, listed.views);
    assert_eq!(exported.imported, None);
    let bytes = fs::read(exported_path).unwrap();
    let output: Value = serde_json::from_slice(&bytes).unwrap();
    let expected = datazen_ui_api::build_named_view_export(
        &listed.views,
        output["exportedAt"].as_str().unwrap(),
    );
    assert_eq!(bytes, serde_json::to_vec_pretty(&expected).unwrap());

    let empty = root.path().join("empty-import.json");
    fs::write(&empty, br#"{"version":1,"views":[]}"#).unwrap();
    let no_op = request(target.clone(), NamedViewRequest::Import(empty)).unwrap();
    assert_eq!(no_op.imported, Some(0));
    assert_eq!(no_op.views, listed.views);
    assert_eq!(
        request(target.clone(), NamedViewRequest::Export(store.clone()))
            .err()
            .unwrap(),
        "Choose a destination outside the saved-view store."
    );
    assert_eq!(
        request(
            target.clone(),
            NamedViewRequest::Export(root.path().join("missing").join("views.json")),
        )
        .err()
        .unwrap(),
        "Could not save the saved-view file."
    );
    let mut stale = target.clone();
    stale.session = generation.wrapping_add(1);
    assert_eq!(request(stale, NamedViewRequest::List).err().unwrap(), STALE);

    // Neither read/export nor an empty import can replace the store.
    assert_eq!(fs::read(&store).unwrap(), before);
    assert_eq!(
        fs::metadata(&store).unwrap().modified().unwrap(),
        before_modified
    );
    let independent = rusqlite::Connection::open(root.path().join("named-view.db")).unwrap();
    let rows: i64 = independent
        .query_row("SELECT COUNT(*) FROM users", [], |row| row.get(0))
        .unwrap();
    assert_eq!(rows, 60);

    // Mutating requests still persist and retain other scopes.
    let deleted = request(target, NamedViewRequest::Delete("alpha".into())).unwrap();
    assert_eq!(
        deleted
            .views
            .iter()
            .map(|view| view.id.as_str())
            .collect::<Vec<_>>(),
        ["default", "zeta"]
    );
    let committed: Vec<Record> = serde_json::from_slice(&fs::read(store).unwrap()).unwrap();
    assert!(committed.iter().any(|view| view.id == "foreign"));
    assert!(!committed.iter().any(|view| view.id == "alpha"));
}
