const FIELD: &str = "_nativeRedisRecentV1";
use super::*;
use datazen::connection::domain::ConnectionRepository;
use datazen::connection_import::{ImportFormat, ParsedImport};
use datazen_ui_api::native_kv::RedisKeyType;
use serde_json::json;

#[test]
fn v1_history_preserves_tokens_and_rejects_unrecognized_data() {
    let raw = |kind: &str| json!({"db":2,"key":"sensitive-key","kind":kind,"visited_ms":42});
    for token in ["string", "hash", "list", "set", "zset", "stream", "unknown"] {
        let entry: RecentKey = serde_json::from_value(raw(token)).unwrap();
        assert_eq!(entry.kind.token().unwrap_or("unknown"), token);
        assert_eq!(serde_json::to_value(&entry).unwrap(), raw(token));
        assert!(!format!("{entry:?}").contains("sensitive-key"));
    }
    for token in ["any", "sorted_set", "ZSET", "", "ReJSON-RL"] {
        assert!(serde_json::from_value::<RecentKey>(raw(token)).is_err());
    }
    let mut unexpected = raw("set");
    unexpected["value"] = json!("extra");
    assert!(serde_json::from_value::<RecentKey>(unexpected).is_err());
}
use std::os::unix::fs::PermissionsExt;

#[test]
fn independent_writers_cap_entries_and_old_grants_never_return() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::set_permissions(temp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let path = temp.path().canonicalize().unwrap().join("connections.json");
    let mut profile: super::super::ConnectionConfig = serde_json::from_value(json!({
        "id": "same", "name": "Redis", "databaseType": "redis", "host": "a"
    }))
    .unwrap();
    let scope = crate::host_connection_scope();
    let repo = FileConnectionRepository::open(&path).unwrap();
    let other = FileConnectionRepository::open(&path).unwrap();
    repo.save_config(profile.clone()).unwrap();
    let (old, empty) = repo
        .acquire_kv_recent(repo.read_kv_recent_revision("same").unwrap())
        .unwrap();
    assert!(empty.is_empty());
    let entry = |i: u64| RecentKey {
        db: 0,
        key: format!("k{i}"),
        kind: RedisKeyType::String,
        visited_ms: i + 1,
    };
    for i in 0..12 {
        (if i % 2 == 0 { &repo } else { &other })
            .record_kv_recent(&old, entry(i))
            .unwrap();
    }
    let (_, latest) = repo
        .acquire_kv_recent(repo.read_kv_recent_revision("same").unwrap())
        .unwrap();
    assert_eq!(latest.len(), 10);
    assert_eq!(latest[9].key, "k2");
    let (_, stamp) = repo.begin_connection_rename("same").unwrap();
    assert!(repo.rename_connection("same", stamp, "Renamed").unwrap());
    assert_eq!(repo.record_kv_recent(&old, entry(11)).unwrap().len(), 10);

    // Target round-trip cannot resurrect A's previous incarnation.
    profile.host = Some("b".into());
    repo.save_config(profile.clone()).unwrap();
    profile.host = Some("a".into());
    repo.save_config(profile.clone()).unwrap();
    assert!(repo.record_kv_recent(&old, entry(0)).is_err());
    let (pre_import, empty) = repo
        .acquire_kv_recent(repo.read_kv_recent_revision("same").unwrap())
        .unwrap();
    assert!(empty.is_empty());
    repo.record_kv_recent(&pre_import, entry(0)).unwrap();
    // An import is replacement even if its portable fields are identical.
    repo.import_shared_connections(
        &scope,
        ParsedImport {
            format: ImportFormat::DataZen,
            connections: vec![profile.clone()],
            groups: vec![],
            skipped: vec![],
        },
    )
    .unwrap();
    assert!(repo.record_kv_recent(&pre_import, entry(0)).is_err());
    let (pre_delete, empty) = repo
        .acquire_kv_recent(repo.read_kv_recent_revision("same").unwrap())
        .unwrap();
    assert!(empty.is_empty());
    repo.record_kv_recent(&pre_delete, entry(0)).unwrap();
    let public = futures_executor::block_on(repo.get(&scope, "same"))
        .unwrap()
        .unwrap();
    assert!(serde_json::to_value(public).unwrap().get(FIELD).is_none());
    futures_executor::block_on(repo.delete(&scope, "same")).unwrap();
    assert!(!std::fs::read_to_string(&path).unwrap().contains(FIELD));
    repo.save_config(profile).unwrap();
    assert!(repo.record_kv_recent(&pre_delete, entry(1)).is_err());
    assert!(repo
        .acquire_kv_recent(repo.read_kv_recent_revision("same").unwrap())
        .unwrap()
        .1
        .is_empty());
}

#[test]
fn clear_rotates_grant_and_saved_revision_is_single_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::set_permissions(temp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let path = temp.path().canonicalize().unwrap().join("connections.json");
    let mut profile: super::super::ConnectionConfig = serde_json::from_value(json!({
        "id": "same", "name": "Redis", "databaseType": "redis", "host": "a"
    }))
    .unwrap();
    let repo = FileConnectionRepository::open(&path).unwrap();
    repo.save_config(profile.clone()).unwrap();
    let stale = repo.read_kv_recent_revision("same").unwrap();
    profile.host = Some("b".into());
    repo.save_config(profile.clone()).unwrap();
    profile.host = Some("a".into());
    repo.save_config(profile).unwrap();
    assert!(repo.acquire_kv_recent(stale).is_err());
    let before_acquire = repo.read_kv_recent_revision("same").unwrap();
    let (grant, _) = repo
        .acquire_kv_recent(repo.read_kv_recent_revision("same").unwrap())
        .unwrap();
    assert!(repo.acquire_kv_recent(before_acquire).is_err());
    let entry = || RecentKey {
        db: 0,
        key: "old".into(),
        kind: RedisKeyType::String,
        visited_ms: 1,
    };
    let current = |grant: &RecentGrant| {
        let ticket = grant.delete_ticket().unwrap();
        assert!(repo
            .saved_delete_ticket_current(&crate::host_connection_scope(), &ticket)
            .unwrap());
    };
    current(&grant);
    repo.record_kv_recent(&grant, entry()).unwrap();
    current(&grant);
    let after = repo.clear_kv_recent(&grant).unwrap();
    current(&after);
    assert!(repo.record_kv_recent(&grant, entry()).is_err());
    assert!(repo.clear_kv_recent(&grant).is_err());
    assert!(repo
        .acquire_kv_recent(repo.read_kv_recent_revision("same").unwrap())
        .unwrap()
        .1
        .is_empty());
    assert_eq!(repo.record_kv_recent(&after, entry()).unwrap().len(), 1);
    current(&after);
    let replacement = path.with_extension("replacement");
    std::fs::copy(&path, &replacement).unwrap();
    std::fs::rename(replacement, path).unwrap();
    assert_eq!(repo.record_kv_recent(&after, entry()).unwrap().len(), 1);
    assert!(after.delete_ticket().is_none());
}

#[test]
fn native_default_gate_and_snapshot_do_not_migrate_legacy_credentials() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path().canonicalize().unwrap();
    let root = base.join("datazen-native");
    std::fs::create_dir(&root).unwrap();
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700)).unwrap();
    let path = root.join("connections.json");
    let xdg = Some(base.as_os_str().to_owned());
    assert!(eligible_default(&path, None, xdg.clone(), None));
    assert!(!eligible_default(
        &path,
        Some(OsString::new()),
        xdg.clone(),
        None
    ));
    assert!(!eligible_default(
        &path,
        None,
        Some("relative".into()),
        None
    ));
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!eligible_default(&path, None, xdg, None));
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700)).unwrap();
    let contents = r#"{"connections":[{"id":"same","name":"Redis","databaseType":"redis","host":"a","password":"synthetic-legacy"}]}"#;
    std::fs::write(&path, contents).unwrap();
    let repo = FileConnectionRepository::open(&path).unwrap();
    let (config, revision, _) = repo.read_kv_recent_snapshot_at("same").unwrap();
    assert!(config.password.as_deref() == Some("synthetic-legacy"));
    assert_eq!(config.host.as_deref(), Some("a"));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), contents);
    assert!(repo.key.lock().unwrap().is_none());
    assert!(repo.acquire_kv_recent(revision).is_ok());
}

#[test]
fn malformed_bucket_is_an_error_without_replacement() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::set_permissions(temp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let path = temp.path().canonicalize().unwrap().join("connections.json");
    let contents = r#"{"connections":[{"id":"same","name":"Redis","databaseType":"redis","_nativeRedisRecentV1":"bad"}]}"#;
    std::fs::write(&path, contents).unwrap();
    let repo = FileConnectionRepository::open(&path).unwrap();
    assert!(repo
        .acquire_kv_recent(repo.read_kv_recent_revision("same").unwrap())
        .is_err());
    assert_eq!(std::fs::read_to_string(path).unwrap(), contents);
}
