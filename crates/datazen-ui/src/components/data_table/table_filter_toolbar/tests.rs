use super::TableFilterToolbarVm;

#[test]
fn filter_active_is_derived_from_the_real_manual_toggle_flags() {
    let mut vm = TableFilterToolbarVm::default();
    assert!(!vm.filter_active());
    vm.applied_filter_count = 1;
    assert!(vm.filter_active(), "applied filters light the button up");
    vm.applied_filter_count = 0;
    vm.draft_filter_count = 2;
    assert!(vm.filter_active(), "draft filters light the button up");
    vm.draft_filter_count = 0;
    vm.filter_panel_open = true;
    assert!(vm.filter_active(), "open panel lights the button up");
}
