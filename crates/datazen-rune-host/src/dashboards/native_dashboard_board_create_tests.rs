use super::*;
use datazen_ui_api::native_dashboard_board_create::{Error, Request, MAX_NAME_BYTES};

fn request(expected: &NativeDashboardBoard, name: impl Into<String>) -> Request {
    Request {
        expected: expected.clone(),
        name: name.into(),
    }
}

fn with_second_board(path: &Path) -> (FileDashboardStore, NativeDashboardBoard) {
    let first = FileDashboardStore::open(path)
        .unwrap()
        .create_first_board("Same name")
        .unwrap();
    let mut document: DashboardDocument =
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    document
        .dashboards
        .push(dashboard_rules::dashboard_to_record(&empty_dashboard(
            "fixture-second",
            "Earlier board",
        )));
    std::fs::write(path, serde_json::to_vec(&document).unwrap()).unwrap();
    (FileDashboardStore::open(path).unwrap(), first)
}

#[test]
fn empty_catalog_lacks_capability_but_singleton_can_append_an_empty_board() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dashboards.json");
    let store = FileDashboardStore::open(&path).unwrap();
    let nonexistent = NativeDashboardBoard {
        id: "default".into(),
        name: "First".into(),
    };
    assert!(!store.supports_native_board_creation());
    assert_eq!(
        store.create_native_board_using(request(&nonexistent, "Panel"), || panic!(
            "empty catalog allocated an ID"
        )),
        Err(Error::Unavailable)
    );
    assert!(!path.exists());

    let first = store.create_first_board("First").unwrap();
    assert!(store.supports_native_board_creation());
    let id = "b70263ea-b23c-4700-8e7d-047d1e2271d2".to_owned();
    let added = store
        .create_native_board_using(request(&first, "Panel"), || id.clone())
        .unwrap();
    assert_eq!(
        added,
        NativeDashboardBoard {
            id,
            name: "Panel".into()
        }
    );
    assert_ne!(added.id, first.id);
    let reopened = FileDashboardStore::open(&path).unwrap();
    assert_eq!(
        reopened.list_native_dashboard_boards().unwrap(),
        vec![first.clone(), added.clone()]
    );
    let document: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(document["dashboards"][0]["id"], first.id);
    assert_eq!(document["dashboards"][0]["name"], first.name);
    assert_eq!(document["dashboards"][1]["id"], added.id);
    assert_eq!(document["widgets"], serde_json::json!([]));
    assert!(document
        .get("workflow_captures")
        .and_then(serde_json::Value::as_array)
        .is_none_or(Vec::is_empty));
}

#[test]
fn append_empty_board_preserves_default_and_supports_duplicate_label() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dashboards.json");
    let (store, first) = with_second_board(&path);
    assert!(store.supports_native_board_creation());
    let before = store.list_native_dashboard_boards().unwrap();
    let prior: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();

    let id = "310422ca-853a-4ca5-906b-4192c9d18c88".to_owned();
    let added = store
        .create_native_board_using(request(&first, " Same name "), || id.clone())
        .unwrap();
    assert_eq!(
        added,
        NativeDashboardBoard {
            id,
            name: first.name.clone()
        }
    );
    assert_ne!(first.id, added.id);
    let next: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let mut without_new = next.clone();
    let boards = without_new["dashboards"].as_array_mut().unwrap();
    assert_eq!(boards.len(), 3);
    boards.pop();
    assert_eq!(without_new, prior);

    let registry = FileWorkflowStore::open(&dir.path().join("workflows.json")).unwrap();
    assert_eq!(
        store.legacy_native_report_board(&registry).unwrap(),
        Some(first.clone())
    );
    let mut expected = before;
    expected.push(added.clone());
    assert_eq!(
        FileDashboardStore::open(&path)
            .unwrap()
            .list_native_dashboard_boards()
            .unwrap(),
        expected
    );
    assert!(store
        .read_native_dashboard(&registry, &added.id)
        .unwrap()
        .unwrap()
        .widgets
        .is_empty());
    let unchanged = std::fs::read(&path).unwrap();
    assert_eq!(
        store.create_native_board_using(request(&first, "Collision"), || added.id.clone()),
        Err(Error::CatalogChanged)
    );
    assert_eq!(std::fs::read(&path).unwrap(), unchanged);
}

#[test]
fn invalid_names_unrecognized_and_stale_catalog_never_publish() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dashboards.json");
    let (store, first) = with_second_board(&path);
    let before = store.list_native_dashboard_boards().unwrap();
    let original = std::fs::read(&path).unwrap();
    for bad in [
        "  ".to_owned(),
        "New\nPanel".to_owned(),
        "é".repeat(MAX_NAME_BYTES),
    ] {
        assert_eq!(
            store.create_native_board_using(request(&first, bad), || panic!(
                "invalid name reached ID allocation"
            )),
            Err(Error::InvalidName)
        );
    }
    let forged = NativeDashboardBoard {
        id: first.id.clone(),
        name: "Stale name".into(),
    };
    assert_eq!(
        store.create_native_board_using(request(&forged, "Panel"), || panic!(
            "stale owner reached ID allocation"
        )),
        Err(Error::CatalogChanged)
    );
    assert_eq!(std::fs::read(&path).unwrap(), original);

    let mut changed: serde_json::Value = serde_json::from_slice(&original).unwrap();
    changed["dashboards"][0]["name"] = "External rename".into();
    let changed = serde_json::to_vec(&changed).unwrap();
    std::fs::write(&path, &changed).unwrap();
    assert_eq!(
        store.create_native_board(request(&first, "Panel")),
        Err(Error::CatalogChanged)
    );
    assert_eq!(std::fs::read(&path).unwrap(), changed);
    assert_eq!(store.list_native_dashboard_boards().unwrap(), before);

    let mut unknown: serde_json::Value = serde_json::from_slice(&original).unwrap();
    unknown["futureAuthority"] = serde_json::json!(["keep"]);
    let unknown = serde_json::to_vec(&unknown).unwrap();
    std::fs::write(&path, &unknown).unwrap();
    let reopened = FileDashboardStore::open(&path).unwrap();
    assert_eq!(
        reopened.create_native_board(request(&first, "Panel")),
        Err(Error::InvalidCatalog)
    );
    assert_eq!(std::fs::read(&path).unwrap(), unknown);
}
