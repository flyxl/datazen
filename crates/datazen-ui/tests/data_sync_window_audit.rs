//! Data Sync navigation and job-status component contracts, independent of
//! the shared native wizard's layout.

use datazen_ui::views::data_sync::data_sync_wizard_nav::DataSyncWizardNav;
use datazen_ui::views::data_sync::use_data_sync_wizard_state::WizardStep;
use datazen_ui::views::{
    DataSyncJobStatusPanel, DataSyncJobStatusPanelVm, DataSyncWindowVm, SyncState,
};
use rune::{Env, Runtime};

#[test]
fn sync_state_step_and_uncertain_outcome_remain_distinct() {
    let mut vm = DataSyncWindowVm::default();
    assert_eq!(vm.wizard.step.as_str(), "endpoints");
    assert_eq!(vm.wizard.sync_state, SyncState::Idle);
    assert!(!vm.run.write_outcome_uncertain);

    vm.wizard.set_step(WizardStep::Compare);
    vm.wizard.set_sync_state(SyncState::Unknown);
    vm.run.write_outcome_uncertain = true;
    assert_eq!(vm.wizard.step.as_str(), "compare");
    assert_eq!(vm.wizard.sync_state, SyncState::Unknown);
    assert!(vm.run.write_outcome_uncertain);
    assert!(!vm.executing());

    let mut finished = DataSyncWindowVm::default();
    finished.wizard.set_step(WizardStep::Result);
    finished.wizard.set_sync_state(SyncState::Done);
    assert_eq!(finished.wizard.step.as_str(), "result");
    assert_eq!(finished.wizard.sync_state, SyncState::Done);
    assert!(!finished.run.write_outcome_uncertain);
    assert!(!finished.show_next());
}

#[test]
fn the_busy_nav_mounts_its_spinner_and_hides_next_late() {
    let mut vm = DataSyncWindowVm::default();
    vm.navigation.busy = true;
    vm.navigation.can_next = true;
    let mut rt = Runtime::new(
        vm,
        |vm: &DataSyncWindowVm, _| {
            DataSyncWizardNav::<DataSyncWindowVm>::new(
                vm.step_index(),
                vm.navigation.busy,
                vm.navigation.can_next,
                vm.show_next(),
            )
            .build(true)
        },
        (1440.0, 816.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    assert!(rt.find("data-sync-next-busy").is_some());
    rt.state.navigation.busy = false;
    rt.state.wizard.step = WizardStep::Preview;
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    assert!(rt.find("data-sync-back").is_some());
    assert!(rt.find("data-sync-next-row").is_none());
    assert!(rt.find("data-sync-next").is_none());
    assert!(rt.find("data-sync-next-busy").is_none());
}

#[test]
fn the_job_status_strip_mounts_from_its_vm() {
    let vm = DataSyncJobStatusPanelVm {
        pending_verification_count: 2,
        hydration_error: Some("恢复失败".to_owned()),
        ..Default::default()
    };
    let mut rt = Runtime::new(
        vm,
        |vm: &DataSyncJobStatusPanelVm, _| {
            DataSyncJobStatusPanel::<DataSyncJobStatusPanelVm>::new(vm.clone()).build(true)
        },
        (1440.0, 816.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    assert!(rt.find("data-sync-job-status-panel").is_some());
    assert!(rt.find("data-sync-pending-hint").is_some());
    assert_eq!(
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("data-sync-hydration-error-text"))
            .and_then(|e| e.text),
        Some("恢复失败".to_owned()),
        "the hydration error passes verbatim"
    );
}
