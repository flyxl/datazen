use super::*;
use crate::store::test_support::sqlite_config;
use std::fs;

#[test]
fn saved_delete_cancellation_and_stale_target_preserve_store_and_never_load_keys() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("connections.json");
    let mut record = serde_json::to_value(sqlite_config("target", None)).unwrap();
    record["password"] = serde_json::json!("synthetic legacy field");
    let sibling = serde_json::to_value(sqlite_config("sibling", None)).unwrap();
    let mut document = serde_json::json!({
        "connections": [record, sibling.clone()],
        "groups": ["untouched"],
        "unknownField": {"keep": true},
    });
    let original = serde_json::to_vec(&document).unwrap();
    fs::write(&path, &original).unwrap();
    let mut repo = FileConnectionRepository::open(&path).unwrap();
    repo.load_key = |_, _| panic!("delete must not use a key");
    let scope = crate::host_connection_scope();

    let cancelled = repo
        .prepare_saved_delete(&scope, "target")
        .unwrap()
        .unwrap();
    assert_eq!(Some(cancelled.name()), record["name"].as_str());
    drop(cancelled);
    assert_eq!(fs::read(&path).unwrap(), original);
    assert!(!path.with_added_extension("lock").exists());

    let stale = repo
        .prepare_saved_delete(&scope, "target")
        .unwrap()
        .unwrap();
    document["connections"][0]["name"] = serde_json::json!("replacement");
    let replaced = serde_json::to_vec(&document).unwrap();
    fs::write(&path, &replaced).unwrap();
    assert_eq!(
        repo.commit_saved_delete(&scope, stale).unwrap(),
        SavedDeleteOutcome::Stale
    );
    assert_eq!(fs::read(&path).unwrap(), replaced);

    let same_bytes = repo
        .prepare_saved_delete(&scope, "target")
        .unwrap()
        .unwrap();
    let same_version_content = dir.path().join("replacement.json");
    fs::write(&same_version_content, &replaced).unwrap();
    fs::rename(same_version_content, &path).unwrap();
    assert_eq!(
        repo.commit_saved_delete(&scope, same_bytes).unwrap(),
        SavedDeleteOutcome::Stale
    );
    assert_eq!(fs::read(&path).unwrap(), replaced);

    let matching = repo
        .prepare_saved_delete(&scope, "target")
        .unwrap()
        .unwrap();
    let forbidden = ConnectionScope::new("not-the-desktop-host");
    assert!(repo.commit_saved_delete(&forbidden, matching).is_err());
    assert_eq!(fs::read(&path).unwrap(), replaced);

    let matching = repo
        .prepare_saved_delete(&scope, "target")
        .unwrap()
        .unwrap();
    assert_eq!(
        repo.commit_saved_delete(&scope, matching).unwrap(),
        SavedDeleteOutcome::Removed
    );
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&fs::read(&path).unwrap()).unwrap(),
        serde_json::json!({"connections":[sibling], "groups":["untouched"], "unknownField":{"keep": true}})
    );
    assert!(repo
        .prepare_saved_delete(&scope, "target")
        .unwrap()
        .is_none());
}
