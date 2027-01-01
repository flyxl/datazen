//! Typed receipt ownership and the actual read-only definition state.
use datazen_ui::views::object_browser::{ObjectBrowserVm, KINDS};
use datazen_ui_api::{native_navigator_objects::SchemaObject, ObjectKind};
use std::rc::Rc;

fn sample() -> SchemaObject {
    SchemaObject {
        kind: ObjectKind::Function,
        schema: Some("public".into()),
        name: "lookup".into(),
        signature: Some("integer".into()),
        target_schema: None,
        target_name: None,
    }
}

#[test]
fn load_moves_the_actual_typed_rows_and_refresh_keeps_old_receipts_immutable() {
    let mut vm = ObjectBrowserVm::new(ObjectKind::Function, KINDS.to_vec());
    let rows = vec![sample()];
    let allocation = rows.as_ptr();
    vm.apply_load(Ok(rows));
    assert_eq!(vm.objects.as_ptr(), allocation);
    let old = Rc::clone(&vm.objects);
    vm.begin_load(ObjectKind::Procedure);
    assert!(vm.objects.is_empty());
    assert_eq!(old.as_slice(), &[sample()]);
    assert!(vm.loading);
    assert!(vm.error.is_empty());
}

#[test]
fn actual_definition_success_failure_and_selection_reset_are_exact() {
    let mut vm = ObjectBrowserVm::new(ObjectKind::Function, KINDS.to_vec());
    vm.apply_ddl(Ok("CREATE FUNCTION lookup()".into()));
    assert_eq!(vm.ddl.as_str(), "CREATE FUNCTION lookup()");
    vm.apply_ddl(Err("no ddl".into()));
    assert_eq!(vm.ddl.as_str(), "-- no ddl");
    vm.run_message = "stale".into();
    vm.select_object(&sample());
    assert!(vm.run_message.is_empty());
    assert!(vm.ddl.is_empty());
    assert_eq!(vm.selection_label(), "function · lookup");
}
