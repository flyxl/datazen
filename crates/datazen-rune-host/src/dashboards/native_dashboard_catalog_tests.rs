use super::*;

#[test]
fn reads_two_boards_with_duplicate_names_and_resolves_only_exact_ids() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("dashboards.json");
    let document = DashboardDocument {
        dashboards: vec![
            dashboard_rules::dashboard_to_record(&empty_dashboard("default", "Shared name")),
            dashboard_rules::dashboard_to_record(&empty_dashboard("ops", "Shared name")),
        ],
        widgets: Vec::new(),
        workflow_captures: Vec::new(),
        query_captures: Vec::new(),
        pending_query_reports: Vec::new(),
    };
    let bytes = serde_json::to_vec(&document).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    let store = FileDashboardStore::open(&path).unwrap();
    let rows = store.list_native_dashboard_boards().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].id, "default");
    assert_eq!(rows[1].id, "ops");
    assert_eq!(rows[0].name, rows[1].name);
    assert_eq!(
        store
            .resolve_native_dashboard_board("ops")
            .unwrap()
            .as_ref(),
        Some(&rows[1])
    );
    assert_eq!(
        store
            .resolve_native_dashboard_board("default")
            .unwrap()
            .as_ref(),
        Some(&rows[0])
    );
    for missing in ["not-found", "Shared name", "OPS", " ops ", ""] {
        assert_eq!(store.resolve_native_dashboard_board(missing).unwrap(), None);
    }
    // This projection doesn't change the singleton compatibility path.
    assert_eq!(store.native_board(), Err(UNSUPPORTED_BOARDS.into()));
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(entries_without_writer_lock(root.path()), 1);
}

#[test]
fn empty_and_invalid_catalogs_do_not_create_or_replace_any_files() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("dashboards.json");
    let store = FileDashboardStore::open(&path).unwrap();
    assert!(store.list_native_dashboard_boards().unwrap().is_empty());
    assert_eq!(
        store.resolve_native_dashboard_board("default").unwrap(),
        None
    );
    assert!(!path.exists());

    let document = DashboardDocument {
        dashboards: vec![
            dashboard_rules::dashboard_to_record(&empty_dashboard("duplicate", "First")),
            dashboard_rules::dashboard_to_record(&empty_dashboard("duplicate", "Second")),
        ],
        widgets: Vec::new(),
        workflow_captures: Vec::new(),
        query_captures: Vec::new(),
        pending_query_reports: Vec::new(),
    };
    let data = serde_json::to_vec(&document).unwrap();
    let unknown = br#"{"dashboards":[],"widgets":[],"unknown":["retain"]}"#;
    for invalid in [data.as_slice(), unknown.as_slice()] {
        std::fs::write(&path, invalid).unwrap();
        let store = FileDashboardStore::open(&path).unwrap();
        assert_eq!(
            store.list_native_dashboard_boards(),
            Err(NativeDashboardCatalogError::InvalidCatalog),
        );
        assert_eq!(
            store.resolve_native_dashboard_board("duplicate"),
            Err(NativeDashboardCatalogError::InvalidCatalog),
        );
        assert_eq!(std::fs::read(&path).unwrap(), invalid);
    }
}
