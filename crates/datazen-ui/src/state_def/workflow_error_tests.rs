use super::{WorkflowOperationNotice, WorkflowStore};

#[test]
fn inventory_error_and_banner_borrow_the_same_moved_message_and_dismiss_independently() {
    let mut store = WorkflowStore::default();
    let error = String::from("The signed-in identity changed.");
    let original = error.as_ptr();
    store.note_inventory_failure(error);
    assert_eq!(
        store.workflow_store_error.as_deref(),
        Some("The signed-in identity changed.")
    );
    assert_eq!(
        store.workflow_store_error.as_ref().unwrap().as_ptr(),
        original
    );
    assert_eq!(store.workflow_operation_error().unwrap().as_ptr(), original);
    assert!(matches!(
        store.workflow_operation_notice.as_ref(),
        Some(WorkflowOperationNotice::Inventory)
    ));
    store.dismiss_workflow_operation_error();
    assert!(store.workflow_operation_error().is_none());
    assert_eq!(
        store.workflow_store_error.as_ref().unwrap().as_ptr(),
        original
    );
    store.clear_inventory_error_for_reload();
    assert!(store.workflow_store_error.is_none());
    assert!(store.workflow_operation_error().is_none());
}

#[test]
fn inventory_reload_preserves_existing_banner_equality_and_independent_operation_behavior() {
    let mut store = WorkflowStore::default();
    store.note_inventory_failure("same failure".into());
    store.clear_inventory_error_for_reload();
    assert!(store.workflow_store_error.is_none());
    assert!(store.workflow_operation_error().is_none());

    store.note_inventory_failure("same failure".into());
    store.workflow_operation_notice =
        Some(WorkflowOperationNotice::Operation("same failure".into()));
    store.clear_inventory_error_for_reload();
    assert!(store.workflow_store_error.is_none());
    assert!(store.workflow_operation_error().is_none());

    store.note_inventory_failure("inventory failure".into());
    let independent = String::from("independent operation failure");
    let original = independent.as_ptr();
    store.workflow_operation_notice = Some(WorkflowOperationNotice::Operation(independent));
    store.clear_inventory_error_for_reload();
    assert!(store.workflow_store_error.is_none());
    assert_eq!(
        store.workflow_operation_error(),
        Some("independent operation failure")
    );
    assert_eq!(store.workflow_operation_error().unwrap().as_ptr(), original);
}

#[test]
fn generation_exhaustion_changes_only_the_pane_and_retains_prior_banner_without_cloning() {
    let mut store = WorkflowStore::default();
    store.note_inventory_failure("previous inventory failure".into());
    let original = store.workflow_store_error.as_ref().unwrap().as_ptr();
    store.inventory_generation_exhausted();
    assert_eq!(
        store.workflow_store_error.as_deref(),
        Some("Workflow inventory generation exhausted.")
    );
    assert_eq!(
        store.workflow_operation_error(),
        Some("previous inventory failure")
    );
    assert_eq!(store.workflow_operation_error().unwrap().as_ptr(), original);
    assert!(matches!(
        store.workflow_operation_notice.as_ref(),
        Some(WorkflowOperationNotice::Operation(_))
    ));
    store.dismiss_workflow_operation_error();
    store.inventory_generation_exhausted();
    assert!(store.workflow_operation_error().is_none());
    store.workflow_operation_notice = Some(WorkflowOperationNotice::Operation(
        "independent operation".into(),
    ));
    store.inventory_generation_exhausted();
    assert_eq!(
        store.workflow_operation_error(),
        Some("independent operation")
    );
}
