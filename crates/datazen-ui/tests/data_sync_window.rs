//! Data Sync model and dialog behavior. Layout and interaction tests mount
//! the native migration wizard in views/native_transfer/wizard_window_tests.rs.

use datazen_ui::views::data_sync::data_sync_compare_step::SyncState;
use datazen_ui::views::data_sync::use_data_sync_wizard_state::WizardStep;
use datazen_ui::views::{DataSyncDialogs, DataSyncDialogsVm, DataSyncWindowVm};
use rune::{Env, Runtime};

#[test]
fn the_vm_derivations_pin_the_react_rules() {
    let mut vm = DataSyncWindowVm::default();
    // The seeds: endpoints, idle, nothing selected.
    assert_eq!(vm.step_index(), 0);
    assert!(vm.narrow_layout(), "endpoints is a narrow step");
    assert!(vm.show_next(), "the next shows before the preview");
    assert!(!vm.executing());

    vm.wizard.step = WizardStep::Objects;
    assert_eq!(vm.step_index(), 2);
    assert!(!vm.narrow_layout(), "objects takes the wide column");
    assert!(vm.show_next());

    vm.wizard.step = WizardStep::Preview;
    assert_eq!(vm.step_index(), 4);
    assert!(
        !vm.show_next(),
        "the preview navigates with the execute bar"
    );

    vm.wizard.step = WizardStep::Result;
    assert_eq!(vm.step_index(), 5);
    assert!(vm.narrow_layout(), "result is a narrow step");
    assert!(!vm.show_next());

    vm.wizard.sync_state = SyncState::Executing;
    assert!(vm.executing(), "syncState === 'executing'");

    // The status bar's fallback (JS `||`): the empty string falls back.
    assert_eq!(vm.status_text(), datazen_ui::i18n::t("common.dataSync"));
    vm.feedback.status_msg = "同步完成".to_owned();
    assert_eq!(vm.status_text(), "同步完成");
}

#[test]
fn the_dialogs_open_and_close_on_the_same_runtime() {
    let mut rt = Runtime::new(
        DataSyncDialogsVm {
            error_open: true,
            error_msg: "对比失败".to_owned(),
            ..Default::default()
        },
        |state: &DataSyncDialogsVm, _| {
            DataSyncDialogs::<DataSyncDialogsVm>::new(state.clone())
                .on_close_error(|s| s.error_open = false)
                .build(true)
        },
        (1440.0, 816.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    assert!(rt.find("data-sync-dialogs").is_some());
    assert!(rt.find("data-sync-error-dialog").is_some());
    assert!(rt.find("data-sync-error").is_some());
    let (x, y) = rt.find("data-sync-error-ok").expect("dismiss the error");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
    assert!(!rt.state.error_open);
    assert!(rt.find("data-sync-dialogs").is_some());
    assert!(rt.find("data-sync-error-dialog").is_none());
}
