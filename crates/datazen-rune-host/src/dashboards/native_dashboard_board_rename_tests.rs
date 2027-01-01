use super::*;
use datazen_ui_api::native_dashboard_board_rename::{Error, Outcome, Request, MAX_NAME_BYTES};

fn expected(id: &str, name: &str) -> NativeDashboardBoard {
    NativeDashboardBoard {
        id: id.into(),
        name: name.into(),
    }
}

fn rename(
    store: &FileDashboardStore,
    expected: &NativeDashboardBoard,
    new: &str,
) -> Result<Outcome, Error> {
    store.rename_native_board(Request {
        expected: expected.clone(),
        name: new.into(),
    })
}

#[test]
fn updates_only_exact_name_and_timestamp_preserving_widgets_captures_and_order() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dashboards.json");
    let mut a = empty_dashboard(DEFAULT_DASHBOARD_ID, "Prior");
    a.created_at = "2000-01-01T00:00:00Z".into();
    a.updated_at = "2001-01-01T00:00:00Z".into();
    a.refresh_paused = true;
    a.enabled = false;
    let b = empty_dashboard("other", "Same");
    let widget =
        visible_workflow_widget(&a, "fixture-flow", "Report".into(), ViewMode::Table, None);
    let before = DashboardDocument {
        dashboards: vec![
            dashboard_rules::dashboard_to_record(&a),
            dashboard_rules::dashboard_to_record(&b),
        ],
        widgets: vec![dashboard_rules::widget_to_record(&widget, &a.id, 0)],
        workflow_captures: vec![DashboardWorkflowCapture {
            board_id: a.id.clone(),
            widget_id: widget.id,
            workflow_id: "fixture-flow".into(),
            run_id: "fixture-run".into(),
        }],
        query_captures: Vec::new(),
        pending_query_reports: Vec::new(),
    };
    let prior = serde_json::to_value(&before).unwrap();
    std::fs::write(&path, serde_json::to_vec(&prior).unwrap()).unwrap();
    let store = FileDashboardStore::open(&path).unwrap();
    assert!(store.supports_native_board_rename());
    assert_eq!(
        rename(&store, &expected(&a.id, "Prior"), " Same "),
        Ok(Outcome::Renamed(expected(&a.id, "Same")))
    );
    let mut written: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(written["dashboards"][0]["name"], "Same");
    assert_ne!(
        written["dashboards"][0]["updatedAt"],
        prior["dashboards"][0]["updatedAt"]
    );
    written["dashboards"][0]["name"] = prior["dashboards"][0]["name"].clone();
    written["dashboards"][0]["updatedAt"] = prior["dashboards"][0]["updatedAt"].clone();
    assert_eq!(written, prior);
    let reopened = FileDashboardStore::open(&path).unwrap();
    assert_eq!(
        reopened.list_native_dashboard_boards().unwrap(),
        vec![expected(&a.id, "Same"), expected(&b.id, "Same")]
    );
}

#[test]
fn recognized_explicit_empty_optional_arrays_survive_noop_and_real_singleton_rename() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dashboards.json");
    let mut default_board = empty_dashboard(DEFAULT_DASHBOARD_ID, "QA Empty Board Comparison");
    default_board.created_at = "2026-01-04T12:00:00Z".into();
    default_board.updated_at = default_board.created_at.clone();
    default_board.layout.row_height = 80;
    let original = serde_json::json!({
        "dashboards": [dashboard_rules::dashboard_to_record(&default_board)],
        "widgets": [],
        "workflow_captures": [],
    });
    let bytes = serde_json::to_vec_pretty(&original).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    let store = FileDashboardStore::open(&path).unwrap();
    let board = expected(DEFAULT_DASHBOARD_ID, "QA Empty Board Comparison");
    assert_eq!(
        rename(&store, &board, "QA Empty Board Comparison"),
        Ok(Outcome::Unchanged(board.clone()))
    );
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    let target = expected(DEFAULT_DASHBOARD_ID, "QA Renamed Default Board");
    assert_eq!(
        rename(&store, &board, &target.name),
        Ok(Outcome::Renamed(target.clone()))
    );
    let mut after: serde_json::Value =
        serde_json::from_reader(std::fs::File::open(&path).unwrap()).unwrap();
    assert_eq!(after["workflow_captures"], serde_json::json!([]));
    assert!(after.get("query_captures").is_none());
    assert_eq!(after["dashboards"][0]["name"], target.name);
    assert_ne!(
        after["dashboards"][0]["updatedAt"],
        original["dashboards"][0]["updatedAt"]
    );
    after["dashboards"][0]["name"] = original["dashboards"][0]["name"].clone();
    after["dashboards"][0]["updatedAt"] = original["dashboards"][0]["updatedAt"].clone();
    assert_eq!(after, original);
    assert_eq!(
        FileDashboardStore::open(&path)
            .unwrap()
            .native_board()
            .unwrap(),
        Some(target)
    );
}

#[test]
fn optional_encoding_is_the_only_comparison_exception_and_second_read_is_exact() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dashboards.json");
    let store = FileDashboardStore::open(&path).unwrap();
    let board = store.create_first_board("Original").unwrap();
    let (held, raw, metadata) = store.rename_disk_snapshot(true).unwrap();
    let mut candidate: serde_json::Value = serde_json::from_slice(&raw).unwrap();
    candidate["dashboards"][0]["name"] = "Replacement".into();
    let mut representation_only: serde_json::Value = serde_json::from_slice(&raw).unwrap();
    representation_only["query_captures"] = serde_json::json!([]);
    let rep = serde_json::to_vec(&representation_only).unwrap();
    std::fs::write(&path, &rep).unwrap();
    assert_eq!(
        store.publish_renamed_document(&held, &raw, &metadata, &candidate),
        Err(Error::CatalogChanged)
    );
    assert_eq!(std::fs::read(&path).unwrap(), rep);
    assert_eq!(
        rename(&store, &board, &board.name),
        Ok(Outcome::Unchanged(board.clone()))
    );

    let mut nested = representation_only;
    nested["dashboards"][0]["futureFlag"] = serde_json::json!({"keep": true});
    let unknown = serde_json::to_vec(&nested).unwrap();
    std::fs::write(&path, &unknown).unwrap();
    let reopened = FileDashboardStore::open(&path).unwrap();
    assert_eq!(
        rename(&reopened, &board, "Replacement"),
        Err(Error::CatalogChanged)
    );
    assert_eq!(
        rename(&reopened, &board, &board.name),
        Err(Error::CatalogChanged)
    );
    assert_eq!(std::fs::read(&path).unwrap(), unknown);
}

#[test]
fn singleton_same_name_rechecks_disk_but_never_writes_and_bad_input_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dashboards.json");
    let store = FileDashboardStore::open(&path).unwrap();
    assert!(!store.supports_native_board_rename());
    let board = store.create_first_board("Original").unwrap();
    assert!(store.supports_native_board_rename());
    let prior = std::fs::read(&path).unwrap();
    assert_eq!(
        rename(&store, &board, "  Original  "),
        Ok(Outcome::Unchanged(board.clone()))
    );
    for invalid in [
        "  ".to_owned(),
        "name\n".to_owned(),
        "é".repeat(MAX_NAME_BYTES),
    ] {
        assert_eq!(rename(&store, &board, &invalid), Err(Error::InvalidName));
    }
    assert_eq!(
        rename(&store, &expected("missing", "Original"), "Replacement"),
        Err(Error::CatalogChanged)
    );
    assert_eq!(
        rename(&store, &expected(&board.id, "Old"), "Replacement"),
        Err(Error::CatalogChanged)
    );
    assert_eq!(std::fs::read(&path).unwrap(), prior);
    assert_eq!(store.native_board().unwrap(), Some(board.clone()));

    let mut drift: serde_json::Value = serde_json::from_slice(&prior).unwrap();
    drift["dashboards"][0]["enabled"] = serde_json::json!(false);
    let drift = serde_json::to_vec(&drift).unwrap();
    std::fs::write(&path, &drift).unwrap();
    assert_eq!(
        rename(&store, &board, "Original"),
        Err(Error::CatalogChanged)
    );
    assert_eq!(
        rename(&store, &board, "Replacement"),
        Err(Error::CatalogChanged)
    );
    assert_eq!(std::fs::read(&path).unwrap(), drift);

    let mut unknown: serde_json::Value = serde_json::from_slice(&prior).unwrap();
    unknown["futureAuthority"] = serde_json::json!(["keep"]);
    let unknown = serde_json::to_vec(&unknown).unwrap();
    std::fs::write(&path, &unknown).unwrap();
    let other = FileDashboardStore::open(&path).unwrap();
    assert!(!other.supports_native_board_rename());
    assert_eq!(
        rename(&other, &board, "Replacement"),
        Err(Error::InvalidCatalog)
    );
    assert_eq!(std::fs::read(&path).unwrap(), unknown);

    let mut duplicate: serde_json::Value = serde_json::from_slice(&prior).unwrap();
    let rows = duplicate["dashboards"].as_array_mut().unwrap();
    rows.push(rows[0].clone());
    let duplicate = serde_json::to_vec(&duplicate).unwrap();
    std::fs::write(&path, &duplicate).unwrap();
    let other = FileDashboardStore::open(&path).unwrap();
    assert!(!other.supports_native_board_rename());
    assert_eq!(
        rename(&other, &board, "Replacement"),
        Err(Error::InvalidCatalog)
    );
    assert_eq!(std::fs::read(&path).unwrap(), duplicate);
}
