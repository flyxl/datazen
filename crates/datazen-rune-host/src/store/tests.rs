use super::*;
use crate::store::test_support::file_store;
use datazen::connection::application::ConnectionService;
use datazen_ui_api::ports::ConnectionPort;
use datazen_ui_api::DesktopAdapter;
use std::sync::Arc;

/// A stored profile with credentials for round-trip and redaction tests.
fn config(id: &str, name: &str) -> ConnectionConfig {
    use datazen_driver_api::SslMode;
    ConnectionConfig {
        id: id.into(),
        name: name.into(),
        database_type: "sqlite".into(),
        host: None,
        port: None,
        database: Some(format!("{id}.db")),
        schema: None,
        username: Some("user".into()),
        password: Some("secret".into()),
        ssl_mode: SslMode::default(),
        connection_timeout: 30,
        max_pool_size: 10,
        ssh_tunnel: None,
        tunnel_kind: None,
        tunnel_id: None,
        http_proxy_tunnel: None,
        websocket_tunnel: None,
        color_tag: None,
        group: None,
        last_connected_at: None,
        server_version: None,
        options: None,
        read_only: false,
        pinned: false,
    }
}

fn service(repository: FileConnectionRepository) -> ConnectionService {
    ConnectionService::new(Arc::new(repository))
}

fn temp_store(tag: &str) -> (PathBuf, FileConnectionRepository) {
    let dir =
        std::env::temp_dir().join(format!("datazen-rune-host-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("connections.json");
    let store = file_store(&path);
    (path, store)
}

#[test]
fn a_missing_file_opens_empty_and_the_use_case_lists_nothing() {
    let (path, store) = temp_store("missing");
    assert!(!path.exists(), "nothing is created until the first save");
    let listed =
        futures_executor::block_on(service(store).list_redacted(&desktop_scope())).unwrap();
    assert!(listed.is_empty(), "a fresh install lists no connections");
}

#[test]
fn a_saved_connection_round_trips_through_the_use_case_and_the_file() {
    let (path, store) = temp_store("round-trip");
    futures_executor::block_on(
        service(store).save(&desktop_scope(), config("warehouse", "Warehouse")),
    )
    .unwrap();

    // The file holds the config, and a fresh process over the same file
    // sees it: the store's whole point.
    let raw = std::fs::read_to_string(&path).unwrap();
    assert!(
        raw.contains("\"warehouse\""),
        "the id is in the file: {raw}"
    );
    let reopened = file_store(&path);
    let listed =
        futures_executor::block_on(service(reopened).list_redacted(&desktop_scope())).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, "warehouse");
    assert_eq!(listed[0].name, "Warehouse");
    assert_ne!(
        listed[0].password.as_deref(),
        Some("secret"),
        "the list is redacted"
    );
}

#[test]
fn delete_and_reorder_land_in_the_file() {
    let (path, store) = temp_store("mutations");
    let service = service(store);
    let scope = desktop_scope();
    for id in ["alpha", "beta", "gamma"] {
        futures_executor::block_on(service.save(&scope, config(id, id))).unwrap();
    }
    futures_executor::block_on(service.reorder(&scope, vec!["gamma".into(), "alpha".into()]))
        .unwrap();
    futures_executor::block_on(service.delete(&scope, "beta")).unwrap();

    let service = ConnectionService::new(Arc::new(file_store(&path)));
    let listed = futures_executor::block_on(service.list_plain(&scope)).unwrap();
    let ids: Vec<&str> = listed.iter().map(|config| config.id.as_str()).collect();
    assert_eq!(ids, vec!["gamma", "alpha"], "reorder kept, delete removed");

    futures_executor::block_on(service.touch_last_connected_at(&scope, "gamma")).unwrap();
    let listed = futures_executor::block_on(service.list_plain(&scope)).unwrap();
    assert!(
        listed[0].last_connected_at.is_some(),
        "the connect stamp landed"
    );
}

#[test]
fn a_failed_delete_can_be_retried_without_losing_the_saved_connection() {
    let (path, store) = temp_store("delete-retry");
    let scope = desktop_scope();
    let config = test_support::sqlite_config("local", None);
    futures_executor::block_on(async {
        store.save(&scope, config).await.unwrap();
        let obstruction = path.with_added_extension("lock");
        std::fs::remove_file(&obstruction).unwrap();
        std::fs::create_dir(&obstruction).unwrap();
        assert!(store.delete(&scope, "local").await.is_err());
        assert!(store.get(&scope, "local").await.unwrap().is_some());

        std::fs::remove_dir(obstruction).unwrap();
        store.delete(&scope, "local").await.unwrap();
        let reopened = file_store(&path);
        assert!(reopened.get(&scope, "local").await.unwrap().is_none());
    });
}

#[test]
fn a_corrupt_file_refuses_to_open() {
    let (path, _store) = temp_store("corrupt");
    std::fs::write(&path, "{ not json").unwrap();
    let error = FileConnectionRepository::open(&path).unwrap_err();
    assert!(
        error.contains("parse"),
        "the sentence names the failure: {error}"
    );
}

#[test]
fn the_adapter_lists_the_file_store_through_the_desktop_seam() {
    let (path, store) = temp_store("seam");
    let service = service(store);
    let scope = desktop_scope();
    futures_executor::block_on(async {
        service
            .save(&scope, config("warehouse", "Warehouse"))
            .await
            .unwrap();
        service
            .save(&scope, config("reports", "Reports"))
            .await
            .unwrap();
        service
            .reorder(&scope, vec!["reports".into(), "warehouse".into()])
            .await
            .unwrap();
    });

    let repository = Arc::new(file_store(&path));
    let mut adapter = crate::LiveAdapter::with_data_dir(repository, path.parent().unwrap());
    let listed = adapter.list_connections().unwrap();
    let profiles: Vec<_> = listed
        .iter()
        .map(|profile| {
            (
                profile.id.as_str(),
                profile.name.as_str(),
                profile.engine.as_str(),
            )
        })
        .collect();
    assert_eq!(
        profiles,
        [
            ("reports", "Reports", "sqlite"),
            ("warehouse", "Warehouse", "sqlite")
        ]
    );
}

#[test]
fn passwords_seal_on_save_and_reveal_on_get() {
    let (path, store) = temp_store("seal");
    let scope = desktop_scope();
    let mut config = test_support::sqlite_config("secret", None);
    config.password = Some("hunter2".into());
    futures_executor::block_on(store.save(&scope, config)).unwrap();

    // The file on disk carries no plaintext password.
    let on_disk = std::fs::read_to_string(&path).unwrap();
    assert!(
        !on_disk.contains("hunter2"),
        "the plaintext never lands: {on_disk}"
    );
    assert!(
        on_disk.contains("password"),
        "the field is there, sealed: {on_disk}"
    );

    // A fresh store over the same file reveals it on get.
    let store = file_store(&path);
    let got = futures_executor::block_on(store.get(&scope, "secret"))
        .unwrap()
        .expect("the connection is there");
    assert_eq!(got.password.as_deref(), Some("hunter2"));

    // The listing reveals it too (best-effort path, key available).
    let listed = futures_executor::block_on(store.list(&scope)).unwrap();
    assert_eq!(
        listed
            .iter()
            .find(|c| c.id == "secret")
            .and_then(|c| c.password.clone()),
        Some("hunter2".into())
    );
}

#[test]
fn an_encrypted_password_without_a_key_is_an_honest_unavailability() {
    // Write a sealed password with the file backend in one directory,
    // then move only the store to another with an unavailable keyring.
    // The reveal must report a missing key and keep the ciphertext private.
    let dir =
        std::env::temp_dir().join(format!("datazen-rune-store-closed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let write_dir = dir.join("write");
    std::fs::create_dir_all(&write_dir).unwrap();
    let scope = desktop_scope();
    let store = file_store(&write_dir.join("connections.json"));
    let mut config = test_support::sqlite_config("sealed", None);
    config.password = Some("open-sesame".into());
    futures_executor::block_on(store.save(&scope, config)).unwrap();

    // Only the store moves; the key file stays behind.
    let read_dir = dir.join("read");
    std::fs::create_dir_all(&read_dir).unwrap();
    std::fs::copy(
        write_dir.join("connections.json"),
        read_dir.join("connections.json"),
    )
    .unwrap();

    let mut store = FileConnectionRepository::open(&read_dir.join("connections.json")).unwrap();
    store.load_key = crate::secrets::unavailable_keyring;
    // The keyring backend cannot be reached and no key file exists: the
    // reveal fails closed.
    let error = futures_executor::block_on(store.get(&scope, "sealed"))
        .err()
        .expect("missing key must be reported");
    assert!(
        error
            .to_string()
            .contains("saved connection password is unavailable"),
        "the sentence names the unavailability: {error}"
    );
    assert!(
        error.to_string().contains("DATAZEN_NATIVE_KEYRING=file"),
        "the sentence names the escape hatch: {error}"
    );
    // The listing stays whole: the password is absent, not leaked.
    let listed = futures_executor::block_on(store.list(&scope)).unwrap();
    let listed = listed.iter().find(|c| c.id == "sealed").unwrap();
    assert!(listed.password.is_none(), "no ciphertext in the listing");
}
