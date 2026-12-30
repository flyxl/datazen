use datazen_ui::views::{DataSyncJobStatusPanel, DataSyncJobStatusPanelVm};
use rune::{Env, Runtime};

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
