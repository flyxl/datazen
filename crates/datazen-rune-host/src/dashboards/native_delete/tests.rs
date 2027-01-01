use std::{fs, path::Path};

use datazen::shared::id::OrganizationId;
use datazen_ui_api::{native_dashboard_delete::Widget, NativeDashboardBoard};

use super::*;
use crate::dashboards::{dashboard_rules, empty_dashboard, visible_workflow_widget, ViewMode};

fn fixture(path: &Path) -> (FileDashboardStore, DashboardDocument, Target) {
    let other = empty_dashboard("default", "Same Name");
    let board = empty_dashboard("ops", "Same Name");
    let make_widget = |board: &_, id: &str| {
        let mut widget = visible_workflow_widget(
            board,
            "workflow",
            "Same Title".into(),
            ViewMode::Table,
            None,
        );
        widget.id = id.to_owned();
        dashboard_rules::widget_to_record(&widget, &board.id, 0)
    };
    let initial = DashboardDocument {
        dashboards: vec![
            dashboard_rules::dashboard_to_record(&other),
            dashboard_rules::dashboard_to_record(&board),
        ],
        widgets: vec![
            make_widget(&other, "other-widget"),
            make_widget(&board, "widget"),
        ],
        ..DashboardDocument::default()
    };
    let target = Target {
        board: NativeDashboardBoard {
            id: board.id,
            name: board.name,
        },
        widget: Some(Widget {
            id: "widget".into(),
            title: "Same Title".into(),
            workflow_id: "workflow".into(),
        }),
    };
    fs::write(path, serde_json::to_vec(&initial).unwrap()).unwrap();
    (FileDashboardStore::open(path).unwrap(), initial, target)
}

#[test]
fn native_dashboard_delete_requires_current_owner_and_target() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dashboards.json");
    let (store, mut initial, target) = fixture(&path);
    let scope = host_scope();
    let foreign = OrganizationScope::new(OrganizationId::new("other-organization"));
    let foreign_board = Target {
        board: NativeDashboardBoard {
            id: "default".into(),
            name: target.board.name.clone(),
        },
        widget: target.widget.clone(),
    };
    let review = store.prepare_delete(&scope, &target).unwrap();
    assert!(matches!(
        store.prepare_delete(&foreign, &target),
        Err(Error::Missing)
    ));
    assert!(matches!(
        store.prepare_delete(&scope, &foreign_board),
        Err(Error::Missing)
    ));
    assert_eq!(store.confirm_delete(&foreign, &review), Err(Error::Missing));

    // Another window changed the exact visible row without changing its ID.
    initial.widgets[1].title = "New report".into();
    let replaced = serde_json::to_vec(&initial).unwrap();
    fs::write(&path, &replaced).unwrap();
    assert_eq!(store.confirm_delete(&scope, &review), Err(Error::Changed));
    assert_eq!(fs::read(&path).unwrap(), replaced);
    assert!(matches!(
        FileDashboardStore::open(&path)
            .unwrap()
            .prepare_delete(&scope, &target),
        Err(Error::Changed),
    ));
}

#[test]
fn native_dashboard_delete_does_not_reuse_a_review_after_its_catalog_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dashboards.json");
    let (store, initial, target) = fixture(&path);
    let scope = host_scope();
    let board = Target {
        board: target.board.clone(),
        widget: None,
    };
    let board_review = store.prepare_delete(&scope, &board).unwrap();
    let widget_review = store.prepare_delete(&scope, &target).unwrap();
    store.confirm_delete(&scope, &widget_review).unwrap();
    assert_eq!(
        store.confirm_delete(&scope, &widget_review),
        Err(Error::Missing)
    );
    assert_eq!(
        store.confirm_delete(&scope, &board_review),
        Err(Error::Changed)
    );
    let reopened = FileDashboardStore::open(&path).unwrap();
    let current: DashboardDocument = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(current.widgets, initial.widgets[..1]);
    assert_eq!(current.dashboards, initial.dashboards);

    let next = reopened.prepare_delete(&scope, &board).unwrap();
    reopened.confirm_delete(&scope, &next).unwrap();
    let current: DashboardDocument = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(current.widgets, initial.widgets[..1]);
    assert_eq!(current.dashboards, initial.dashboards[..1]);
}

#[test]
fn native_dashboard_delete_permission_failure_preserves_cached_rows_and_can_retry() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dashboards.json");
    let (store, _, target) = fixture(&path);
    let scope = host_scope();
    let review = store.prepare_delete(&scope, &target).unwrap();
    let original = fs::read(&path).unwrap();
    let writable = fs::metadata(&path).unwrap().permissions();
    let mut readonly = writable.clone();
    readonly.set_readonly(true);
    fs::set_permissions(&path, readonly).unwrap();
    assert_eq!(
        store.confirm_delete(&scope, &review),
        Err(Error::SaveFailed)
    );
    assert_eq!(fs::read(&path).unwrap(), original);
    assert_eq!(
        store.prepare_delete(&scope, &target).unwrap().revision,
        review.revision
    );

    fs::set_permissions(&path, writable).unwrap();
    store.confirm_delete(&scope, &review).unwrap();
    assert!(matches!(
        store.prepare_delete(&scope, &target),
        Err(Error::Missing)
    ));
}
