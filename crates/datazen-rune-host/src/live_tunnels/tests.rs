use super::*;
use datazen_ui_api::HttpProxyScheme;

#[test]
fn direct_tunnel_route_preserves_borrowed_and_owned_profiles() {
    use datazen_driver_api::{ConnectionConfig, SslMode, TunnelKind};
    use std::borrow::Cow;

    let path = tempfile::tempdir().unwrap();
    let registry = crate::live::host_registry();
    let driver = futures_executor::block_on(registry.get(&"sqlite".into())).unwrap();
    let mut config: ConnectionConfig = serde_json::from_value(serde_json::json!({
        "id": "direct-fixture", "name": "Direct fixture", "databaseType": "sqlite",
        "database": "disposable.sqlite", "password": "synthetic fixture",
        "options": {"opaque": ["retained", 7]}
    }))
    .unwrap();
    config.ssl_mode = SslMode::VerifyFull;
    let (borrowed, lease) = futures_executor::block_on(route::open(
        path.path(),
        Cow::Borrowed(&config),
        driver.as_ref(),
    ))
    .unwrap();
    assert!(matches!(&borrowed, Cow::Borrowed(original) if std::ptr::eq(*original, &config)));
    assert!(lease.is_none());
    drop(borrowed);

    let owned = config.clone();
    let original_buffer = owned.id.as_ptr();
    let (owned, lease) = futures_executor::block_on(route::open(
        path.path(),
        Cow::Owned(owned),
        driver.as_ref(),
    ))
    .unwrap();
    assert!(matches!(owned, Cow::Owned(ref inner) if inner.id.as_ptr() == original_buffer));
    assert_eq!(
        serde_json::to_value(owned.as_ref()).unwrap(),
        serde_json::to_value(&config).unwrap(),
    );
    assert!(lease.is_none());

    config.tunnel_kind = Some(TunnelKind::Ssh);
    let rejected = futures_executor::block_on(route::open(
        path.path(),
        Cow::Borrowed(&config),
        driver.as_ref(),
    ));
    assert!(matches!(
        rejected,
        Err("This operation cannot open the configured tunnel.")
    ));
    assert!(std::fs::read_dir(path.path()).unwrap().next().is_none());
}

#[cfg(unix)]
#[test]
fn reference_inspection_requires_current_selected_row_and_uncontended_stores() {
    use datazen_ui_api::NativeTunnelReferenceStatus as Status;
    let dir = tempfile::tempdir().unwrap();
    let tunnels = store(dir.path());
    let catalog = serde_json::json!([{"id":"one","name":"Fixture","kind":"httpProxy",
        "httpProxy":{"host":"fixture.invalid","password":"not-a-real-secret"}}]);
    let bytes = serde_json::to_vec(&catalog).unwrap();
    std::fs::write(&tunnels.path, &bytes).unwrap();
    let profile_path = dir.path().join("connections.json");
    std::fs::write(&profile_path, br#"{"connections":[]}"#).unwrap();
    let profiles = crate::FileConnectionRepository::open(&profile_path).unwrap();
    let token = tunnels.inspection_rows().unwrap().remove(0).ticket.unwrap();
    assert!(matches!(
        tunnels.inspect_references(&token, &profiles),
        Status::Unverified
    ));
    assert!(!tunnels.path.with_added_extension("lock").exists());
    assert!(!profile_path.with_added_extension("lock").exists());
    let lock = std::fs::File::create(tunnels.path.with_added_extension("lock")).unwrap();
    let _ = std::fs::File::create(profile_path.with_added_extension("lock")).unwrap();
    assert!(matches!(
        tunnels.inspect_references(&token, &profiles),
        Status::NoneFound
    ));
    lock.lock().unwrap();
    assert!(matches!(
        tunnels.inspect_references(&token, &profiles),
        Status::Unverified
    ));
    lock.unlock().unwrap();

    let linked = br#"{"connections":[{"id":"fixture","name":"Synthetic","databaseType":"sqlite","tunnelId":"one"}]}"#;
    std::fs::write(&profile_path, linked).unwrap();
    assert!(matches!(
        tunnels.inspect_references(&token, &profiles),
        Status::Referenced
    ));
    assert_eq!(std::fs::read(&profile_path).unwrap().as_slice(), linked);
    assert_eq!(std::fs::read(&tunnels.path).unwrap(), bytes);
    let current = tunnels.inspection_rows().unwrap().remove(0).ticket.unwrap();
    assert!(matches!(
        tunnels.inspect_references(&token, &profiles),
        Status::Unverified
    ));
    let mut changed = catalog;
    changed[0]["name"] = "Different".into();
    let bytes = serde_json::to_vec(&changed).unwrap();
    std::fs::write(&tunnels.path, &bytes).unwrap();
    assert!(matches!(
        tunnels.inspect_references(&current, &profiles),
        Status::Unverified
    ));
    assert_eq!(std::fs::read(&tunnels.path).unwrap(), bytes);
}

#[cfg(unix)]
#[test]
fn copy_preserves_encrypted_fields_and_refuses_a_stale_selection() {
    let root = tempfile::tempdir().unwrap();
    let backend = store(root.path());
    let key = crate::secrets::load_master_key(root.path(), backend.keys, true).unwrap();
    let token = encrypt_field("synthetic credential", &key).unwrap();
    let seed = serde_json::json!([
        {"id":"ssh","name":"Example","kind":"ssh","ssh":{"host":"example.invalid","port":22,"username":"fixture","jump":{"host":"jump.invalid","port":22,"username":"fixture","passphrase":token}},"future":true},
        {"id":"http","name":"Example","kind":"httpProxy","httpProxy":{"host":"example.invalid","port":8080,"scheme":"http","password":token}},
        {"id":"ws","name":"Example","kind":"websocket","websocket":{"url":"ws://example.invalid","authToken":token}}
    ]);
    fs::write(&backend.path, serde_json::to_vec(&seed).unwrap()).unwrap();
    let selection = backend.inspection_rows().unwrap();
    for (index, row) in selection.iter().enumerate() {
        let ticket = row.ticket.as_deref().unwrap();
        let copy = backend.copy_saved(ticket, " (copy)").unwrap();
        assert_ne!(copy.id, row.summary.id);
        assert_eq!(copy.name, "Example (copy)");
        let current = backend.strict_document().unwrap();
        assert_eq!(current[index], seed[index]);
        let mut expected = seed[index].clone();
        expected["id"] = copy.id.into();
        expected["name"] = copy.name.into();
        assert_eq!(*current.last().unwrap(), expected);
    }
    let mut changed = backend.strict_document().unwrap();
    changed[0]["future"] = false.into();
    let bytes = serde_json::to_vec(&changed).unwrap();
    fs::write(&backend.path, &bytes).unwrap();
    assert!(matches!(
        backend.copy_saved(selection[0].ticket.as_deref().unwrap(), " (copy)"),
        Err(Error::InvalidDefinition)
    ));
    assert_eq!(fs::read(&backend.path).unwrap(), bytes);
}

pub(super) fn store(root: &Path) -> NativeTunnelFile {
    NativeTunnelFile {
        path: root.join("tunnels.json"),
        keys: crate::secrets::KeyBackend::File,
        #[cfg(unix)]
        inspections: Default::default(),
    }
}

fn proxy(port: u16) -> HttpProxyTunnelConfig {
    HttpProxyTunnelConfig {
        enabled: true,
        host: "127.0.0.1".to_owned(),
        port,
        scheme: HttpProxyScheme::Http,
        username: Some("fixture-user".to_owned()),
        password: None,
        headers: None,
        connect_timeout_secs: Some(30),
    }
}

#[test]
fn saved_http_preflight_carries_exact_bound_id_and_upstream_tls_authority() {
    let root = tempfile::tempdir().unwrap();
    let backend = store(root.path());
    backend
        .save_proxy(
            None,
            "Same label",
            proxy(18080),
            NativeTunnelPassword::Keep,
            || false,
        )
        .unwrap();
    backend
        .save_proxy(
            None,
            "Same label",
            proxy(19090),
            NativeTunnelPassword::Keep,
            || false,
        )
        .unwrap();
    let definitions = backend.summaries().unwrap();
    let mut config = crate::store::test_support::sqlite_config("profile-fixture", None);
    config.database_type = "postgresql".into();
    config.tunnel_id = Some(definitions[1].id.clone());
    config.host = Some("db.fixture.invalid".into());
    config.port = Some(5432);
    config.ssl_mode = datazen_driver_api::SslMode::VerifyFull;
    let plan = backend.plan_saved_http_proxy(&config).unwrap();
    assert_eq!(plan.profile_id, config.id);
    assert_eq!(plan.tunnel_id, definitions[1].id);
    assert_eq!(plan.upstream_host, "db.fixture.invalid");
    assert_eq!(plan.upstream_port, 5432);
    assert!(matches!(
        plan.database_tls,
        datazen_driver_api::SslMode::VerifyFull
    ));
    assert_eq!(plan.proxy_port, 19090);
    assert_eq!(plan.proxy_scheme, datazen_ui_api::HttpProxyScheme::Http);
    config.tunnel_id = Some("missing".into());
    assert!(matches!(
        backend.plan_saved_http_proxy(&config),
        Err(Error::MissingOrUnsupported)
    ));
}

#[test]
fn create_reopen_edit_and_clear_preserve_ciphertext_and_other_records() {
    let root = tempfile::tempdir().unwrap();
    let backend = store(root.path());
    let key = crate::secrets::load_master_key(root.path(), backend.keys, true).unwrap();
    let encoded = encrypt_field("other fixture secret", &key).unwrap();
    let legacy = serde_json::json!({
        "id":"other", "name":"Legacy SSH", "kind":"ssh",
        "ssh":{"password":encoded}, "future":{"flag":true},
    });
    fs::write(&backend.path, serde_json::to_vec(&[&legacy]).unwrap()).unwrap();

    let created = backend
        .save_proxy(
            None,
            " New Proxy ",
            proxy(18080),
            NativeTunnelPassword::Replace("fixture proxy secret".into()),
            || false,
        )
        .unwrap();
    let summaries = backend.summaries().unwrap();
    assert_eq!(summaries.len(), 2);
    assert_eq!(created, summaries[1]);
    let id = &created.id;
    assert_eq!(summaries[1].name, "New Proxy");
    assert_eq!(
        serde_json::to_value(&summaries[1]).unwrap(),
        serde_json::json!({"id":id,"name":"New Proxy","kind":"httpProxy"})
    );

    let disk = backend.document().unwrap();
    assert_eq!(disk[0], legacy);
    let cipher = disk[1]["httpProxy"]["password"].as_str().unwrap();
    assert_ne!(cipher, "fixture proxy secret");
    assert_eq!(decrypt_field(cipher, &key).unwrap(), "fixture proxy secret");

    let fresh = store(root.path());
    let saved = fresh.proxy(id).unwrap();
    assert_eq!(saved.proxy, proxy(18080));
    assert!(saved.password_configured && saved.proxy.password.is_none());
    assert_eq!(fresh.proxy("other"), Err(Error::MissingOrUnsupported));
    let edited = fresh
        .save_proxy(
            Some(id),
            "Rename",
            proxy(18443),
            NativeTunnelPassword::Keep,
            || false,
        )
        .unwrap();
    assert_eq!(edited.id, *id);
    assert_eq!(edited.name, "Rename");
    assert_eq!(edited.kind, SavedTunnelKind::HttpProxy);
    assert_eq!(fresh.summaries().unwrap()[1], edited);
    let changed = fresh.document().unwrap();
    assert_eq!(changed[0], legacy);
    assert_eq!(changed[1]["httpProxy"]["password"], cipher);
    assert_eq!(fresh.proxy(id).unwrap().proxy.port, 18443);

    fresh
        .save_proxy(
            Some(id),
            "Rename",
            proxy(18443),
            NativeTunnelPassword::Clear,
            || false,
        )
        .unwrap();
    assert!(!store(root.path()).proxy(id).unwrap().password_configured);
    assert_eq!(fresh.document().unwrap()[0], legacy);
}

#[test]
fn invalid_or_locked_store_and_missing_id_cannot_replace_saved_records() {
    let root = tempfile::tempdir().unwrap();
    let backend = store(root.path());
    let src = b"[{\"id\":\"same\",\"name\":\"a\",\"kind\":\"ssh\"},{\"id\":\"same\",\"name\":\"b\",\"kind\":\"ssh\"}]";
    fs::write(&backend.path, src).unwrap();
    assert_eq!(backend.summaries(), Err(Error::Unreadable));
    assert_eq!(
        backend.save_proxy(
            None,
            "Proxy",
            proxy(18080),
            NativeTunnelPassword::Keep,
            || false
        ),
        Err(Error::Unreadable)
    );
    assert_eq!(fs::read(&backend.path).unwrap(), src);
    fs::write(&backend.path, b"[]").unwrap();
    assert_eq!(
        backend.save_proxy(
            Some("deleted"),
            "Proxy",
            proxy(18080),
            NativeTunnelPassword::Keep,
            || false
        ),
        Err(Error::MissingOrUnsupported)
    );
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .open(backend.path.with_added_extension("lock"))
        .unwrap();
    lock.lock().unwrap();
    assert_eq!(
        backend.save_proxy(
            None,
            "Proxy",
            proxy(18080),
            NativeTunnelPassword::Keep,
            || false
        ),
        Err(Error::Unwritable)
    );
    assert_eq!(fs::read(&backend.path).unwrap(), b"[]");
}

#[test]
fn saved_password_requires_original_key_and_existing_connection_keys_are_not_replaced() {
    let root = tempfile::tempdir().unwrap();
    let backend = store(root.path());
    assert_eq!(
        backend.save_proxy(
            None,
            "Proxy",
            proxy(18080),
            NativeTunnelPassword::Replace("fixture".into()),
            || false
        ),
        Err(Error::Credential)
    );
    assert!(!backend.path.exists());
    assert!(!root.path().join(".key").exists());
    backend
        .save_proxy(
            None,
            "Proxy",
            proxy(18080),
            NativeTunnelPassword::Replace("fixture".into()),
            || true,
        )
        .unwrap();
    let bytes = fs::read(&backend.path).unwrap();
    let original_key = root.path().join(".key");
    fs::rename(&original_key, root.path().join("original.test-only-key")).unwrap();
    let _other_key = crate::secrets::load_master_key(root.path(), backend.keys, true).unwrap();
    assert_eq!(
        backend.save_proxy(
            None,
            "Not saved",
            proxy(18080),
            NativeTunnelPassword::Replace("fixture".into()),
            || false
        ),
        Err(Error::Credential)
    );
    assert_eq!(fs::read(&backend.path).unwrap(), bytes);
    assert_eq!(backend.summaries().unwrap()[0].name, "Proxy");
}
