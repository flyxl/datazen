use super::*;
#[test]
fn dbx_preview_never_opens_target_and_rejects_extra_fields_or_changed_revision() {
    let temp = tempfile::tempdir().unwrap();
    let fixture = temp.path().canonicalize().unwrap();
    let export = fixture.join("export.json");
    let absent = fixture.join("missing.sqlite");
    let mut payload = serde_json::json!({"format":"dbx-config","connections":[{"id":"fixture-id","db_type":"sqlite","name":"Local DB","database":absent}]});
    fs::write(&export, serde_json::to_vec(&payload).unwrap()).unwrap();
    let preview = ImportPreview::inspect(&export, "").unwrap();
    assert_eq!(preview.name, "Local DB");
    assert_eq!(preview.format(), "DBX");
    assert!(!absent.exists());
    assert!(preview.test().is_err());
    payload["connections"][0]["password"] = serde_json::json!("ignored? no");
    fs::write(&export, serde_json::to_vec(&payload).unwrap()).unwrap();
    assert!(ImportPreview::inspect(&export, "").is_err());
    assert!(preview.verify_export().is_err());
}

#[test]
fn rejects_unknown_extensions_credentials_and_multi_row_exports() {
    let temp = tempfile::tempdir().unwrap();
    let fixture = temp.path().canonicalize().unwrap();
    let source = fixture.join("existing.sqlite");
    {
        let db = rusqlite::Connection::open(&source).unwrap();
        db.execute_batch("CREATE TABLE fixture(x INT);").unwrap();
    }
    let two_rows = serde_json::json!({
        "format":"dbx-config","connections":[
            {"id":"a","db_type":"sqlite","name":"One","database":source},
            {"id":"b","db_type":"sqlite","name":"Two","database":source}]
    });
    let credentialed = serde_json::json!({
        "format":"dbx-config","connections":[
            {"id":"a","db_type":"sqlite","name":"One","database":source,"username":"u","password":"p"}]
    });
    let plain = fixture.join("two.json");
    fs::write(&plain, serde_json::to_vec(&two_rows).unwrap()).unwrap();
    assert!(ImportPreview::inspect(&plain, "").is_err());
    fs::write(&plain, serde_json::to_vec(&credentialed).unwrap()).unwrap();
    assert!(ImportPreview::inspect(&plain, "").is_err());
    // A wrong extension is rejected outright, before any parsing.
    let wrong = fixture.join("export.xml");
    fs::write(&wrong, serde_json::to_vec(&two_rows).unwrap()).unwrap();
    assert!(ImportPreview::inspect(&wrong, "").is_err());
}

#[test]
fn reviewed_dbx_import_publishes_once_and_refuses_stale_export() {
    use datazen::connection::domain::ConnectionRepository;
    let temp = tempfile::tempdir().unwrap();
    let fixture = temp.path().canonicalize().unwrap();
    let export = fixture.join("export.json");
    let source = fixture.join("existing.sqlite");
    let profile = fixture.join("published");
    let rejected = fixture.join("rejected");
    let parent = File::open(&fixture).unwrap();
    {
        let db = rusqlite::Connection::open(&source).unwrap();
        db.execute_batch("CREATE TABLE fixture(x INT); INSERT INTO fixture VALUES (1);")
            .unwrap();
    }
    let source_bytes = fs::read(&source).unwrap();
    let bytes = serde_json::to_vec(&serde_json::json!({
        "format":"dbx-config",
        "connections":[{"id":"export-id","db_type":"sqlite","name":"Local DB","database":source}]
    })).unwrap();
    fs::write(&export, &bytes).unwrap();
    let (preview, proof) = ImportPreview::verify(&export, "").unwrap();
    assert_eq!(proof.name, "Local DB");
    assert!(!profile.exists());
    let saved = preview.publish(&proof, &parent, &profile, 1).unwrap();
    let store =
        crate::FileConnectionRepository::open(&profile.join("connections.json")).unwrap();
    let rows = futures_executor::block_on(store.list(&crate::host_connection_scope())).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, saved.connection_id);
    assert_eq!(rows[0].database.as_deref(), source.to_str());
    assert!(rows[0].read_only && rows[0].password.is_none());
    assert!(!profile.join("sample").exists());
    fs::write(&export, [bytes, vec![b'\n']].concat()).unwrap();
    assert!(preview.publish(&proof, &parent, &rejected, 1).is_err());
    assert!(!rejected.exists());
    assert_eq!(fs::read(&source).unwrap(), source_bytes);
}

#[test]
fn a_datazen_export_with_credentials_stays_outside_the_first_run_scope() {
    let temp = tempfile::tempdir().unwrap();
    let fixture = temp.path().canonicalize().unwrap();
    let source = fixture.join("existing.sqlite");
    {
        let db = rusqlite::Connection::open(&source).unwrap();
        db.execute_batch("CREATE TABLE fixture(x INT);").unwrap();
    }
    // Plaintext DataZen JSON whose single row carries a username — the
    // parser accepts it, the first-run row gate does not.
    let payload = serde_json::json!({
        "app":"DataZen",
        "connections":[{"id":"a","name":"One","database_type":"sqlite",
            "database":source,"username":"u"}]
    });
    let export = fixture.join("export.datazenconnections");
    fs::write(&export, serde_json::to_vec(&payload).unwrap()).unwrap();
    assert!(ImportPreview::inspect(&export, "").is_err());
}
