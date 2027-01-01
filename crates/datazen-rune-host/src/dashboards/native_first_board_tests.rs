use super::*;

#[test]
fn creates_one_real_default_board_and_never_rewrites_it_on_repeat() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("dashboards.json");
    let store = FileDashboardStore::open(&file).unwrap();
    assert!(store.native_board().unwrap().is_none() && !file.exists());
    let created = store.create_first_board("New Dashboard").unwrap();
    assert_eq!(
        (created.id.as_str(), created.name.as_str()),
        ("default", "New Dashboard")
    );
    let bytes = std::fs::read(&file).unwrap();
    let raw: DashboardDocument = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(raw.dashboards.len(), 1);
    assert!(raw.widgets.is_empty());
    assert!(raw.dashboards[0].enabled);
    assert!(!root.path().join("workflows.json").exists());
    assert_eq!(
        store.create_first_board("Must not rename").unwrap(),
        created
    );
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
    let reopened = FileDashboardStore::open(&file).unwrap();
    assert_eq!(reopened.native_board().unwrap(), Some(created));
}

#[test]
fn staged_creation_failure_preserves_original_empty_file_and_cache() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("dashboards.json");
    let prior = b"{\n  \"dashboards\": [], \"widgets\": []\n}";
    std::fs::write(&file, prior).unwrap();
    let store = FileDashboardStore::open(&file).unwrap();
    let result = store.create_first_board_using("Not committed", |store, candidate| {
        let (stage, replace) = store.stage_first_board(candidate)?;
        assert!(replace);
        assert!(stage.as_file().metadata()?.len() > 0); // real written bytes
        Err(io::Error::other("injected failure after staging"))
    });
    assert_eq!(result, Err(DASHBOARD_UNAVAILABLE.into()));
    assert_eq!(std::fs::read(&file).unwrap(), prior);
    assert!(store.native_board().unwrap().is_none());
    assert!(FileDashboardStore::open(&file)
        .unwrap()
        .native_board()
        .unwrap()
        .is_none());
    assert_eq!(entries_without_writer_lock(root.path()), 1);
}

#[test]
fn foreign_rows_unknown_shapes_and_late_writes_are_not_empty() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("dashboards.json");
    let unrecognized = br#"{"dashboards":[],"widgets":[],"otherBoards":["retain"]}"#;
    std::fs::write(&file, unrecognized).unwrap();
    let unknown = FileDashboardStore::open(&file).unwrap();
    assert_eq!(unknown.native_board(), Err(UNSUPPORTED_BOARDS.into()));
    assert_eq!(
        unknown.create_first_board("No overwrite"),
        Err(UNSUPPORTED_BOARDS.into())
    );
    assert_eq!(std::fs::read(&file).unwrap(), unrecognized);

    std::fs::remove_file(&file).unwrap();
    let stale = FileDashboardStore::open(&file).unwrap();
    let foreign = DashboardDocument {
        dashboards: vec![dashboard_rules::dashboard_to_record(&empty_dashboard(
            "outside",
            "Foreign board",
        ))],
        widgets: Vec::new(),
        workflow_captures: Vec::new(),
        query_captures: Vec::new(),
        pending_query_reports: Vec::new(),
    };
    let bytes = serde_json::to_vec(&foreign).unwrap();
    std::fs::write(&file, &bytes).unwrap();
    let current = FileDashboardStore::open(&file).unwrap();
    assert_eq!(current.native_board(), Err(UNSUPPORTED_BOARDS.into()));
    assert_eq!(
        current.create_first_board("Must refuse"),
        Err(UNSUPPORTED_BOARDS.into())
    );
    assert_eq!(
        stale.create_first_board("Stale local snapshot"),
        Err(DASHBOARD_UNAVAILABLE.into())
    );
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
}
