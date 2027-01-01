use super::*;

#[test]
fn connection_import_parses_previews_confirms_and_dedups() {
    let dir = temp_dir("import");
    // The store starts with one connection: "live".
    let store_path = dir.join("connections.json");
    save_connection(
        &store_path,
        sqlite_config(
            "live",
            Some(dir.join("live.db").to_string_lossy().into_owned()),
        ),
    );

    // A real-format export file: the TablePlus builder is the same
    // code path the desktop export uses.
    let export_configs = vec![
        sqlite_config("warehouse", Some("/data/warehouse.db".into())),
        sqlite_config(
            "live",
            Some(dir.join("live.db").to_string_lossy().into_owned()),
        ),
    ];
    let bytes =
        datazen::connection_import::build_tableplus_export(&export_configs, "import-password")
            .expect("the export builds");
    let export_path = dir.join("connections.tableplusconnection");
    std::fs::write(&export_path, bytes).unwrap();

    let mut adapter = LiveAdapter::with_data_dir(
        Arc::new(FileConnectionRepository::open(&store_path).unwrap()),
        &dir,
    );

    // Parse: the preview carries the format and the connections.
    let preview = adapter
        .parse_connections_import(export_path.to_str().unwrap(), "import-password")
        .expect("the export parses");
    assert_eq!(preview.format, "TablePlus");
    assert_eq!(
        preview.connections.len(),
        2,
        "both connections are in the preview"
    );
    assert!(
        preview
            .connections
            .iter()
            .any(|c| c.name == "warehouse" && c.engine == "sqlite"),
        "the sqlite engine is named: {:?}",
        preview.connections
    );

    // Nothing lands before the confirm.
    assert!(
        adapter.confirm_import(9999).is_err(),
        "an unknown handle is refused"
    );

    // Confirm: "warehouse" lands, "live" already exists and is skipped.
    let landed = adapter
        .confirm_import(preview.handle)
        .expect("the confirm saves");
    assert_eq!(landed, 1, "the duplicate name is skipped: {landed}");
    let listed = adapter.list_connections().expect("the store lists");
    assert_eq!(listed.len(), 2, "live + warehouse: {:?}", listed);
    assert!(listed.iter().any(|profile| profile.id == "warehouse"));

    // Importing the same file again lands nothing: every name is taken.
    let preview = adapter
        .parse_connections_import(export_path.to_str().unwrap(), "import-password")
        .expect("the export parses again");
    let landed = adapter
        .confirm_import(preview.handle)
        .expect("the confirm saves");
    assert_eq!(
        landed, 0,
        "a second import of the same file duplicates nothing"
    );
    let listed = adapter.list_connections().expect("the store lists");
    assert_eq!(listed.len(), 2, "still two: {:?}", listed);
}

#[test]
fn a_bad_import_file_is_an_honest_error_and_nothing_lands() {
    let dir = temp_dir("import-bad");
    let store_path = dir.join("connections.json");
    save_connection(&store_path, sqlite_config("live", None));
    let mut adapter = LiveAdapter::with_data_dir(
        Arc::new(FileConnectionRepository::open(&store_path).unwrap()),
        &dir,
    );

    // Garbage: an honest parse error, nothing in the store.
    let bad = dir.join("garbage.tableplusconnection");
    std::fs::write(&bad, b"not an export at all").unwrap();
    let error = adapter
        .parse_connections_import(bad.to_str().unwrap(), "")
        .expect_err("the garbage is refused");
    assert!(!error.is_empty(), "the refusal carries a sentence: {error}");
    assert_eq!(
        adapter.list_connections().unwrap().len(),
        1,
        "nothing landed from the refused file"
    );

    // A missing file is the same honest shape.
    let error = adapter
        .parse_connections_import(dir.join("no-such.json").to_str().unwrap(), "")
        .expect_err("the missing file is refused");
    assert!(!error.is_empty(), "the refusal carries a sentence: {error}");
}
