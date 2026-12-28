//! Transfer job state and verdict rendering. The native wizard's tests
//! exercise the window controls in views/native_transfer/wizard_transfer_tests.rs.

use datazen_ui::i18n::t;
use datazen_ui::views::{
    DataTransferWindowVm, TransferJobResultPanel, TransferPreviewVm, WizardStep,
};
use rune::{Env, Runtime};

fn panel(vm: DataTransferWindowVm) -> Runtime<DataTransferWindowVm> {
    let mut rt = Runtime::new(
        vm,
        |vm: &DataTransferWindowVm, _| {
            TransferJobResultPanel::<DataTransferWindowVm>::new(&vm.job_run)
                .on_re_review(DataTransferWindowVm::handle_re_review_plan)
                .test_id_prefix("data-transfer-job")
                .build(true)
        },
        (1440.0, 816.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt
}

fn element(rt: &Runtime<DataTransferWindowVm>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is laid out"))
}

fn has_key(rt: &Runtime<DataTransferWindowVm>, key: &str) -> bool {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .any(|e| e.key.as_deref() == Some(key))
}

#[test]
fn result_step_reuses_the_shared_verdict_panel_and_blocked_re_review() {
    let mut vm = DataTransferWindowVm::default();
    vm.step = WizardStep::Result;
    vm.job_run.apply_view = Some(datazen_ui::views::TransferApplyJobViewVm {
        job_id: "a1".to_owned(),
        kind: "dataTransferApply".to_owned(),
        state: datazen_ui::views::JobState::Succeeded,
        effect_outcome: Some("unknown".to_owned()),
        progress: datazen_ui::views::JobProgress::default(),
        plan_id: "plan-1".to_owned(),
        plan_digest: "digest-1".to_owned(),
        selection_revision: 1,
        commit_boundaries: Vec::new(),
        artifact_ids: Vec::new(),
        cancelled: false,
        partial: false,
        replayed: false,
        error: Some("handler stage stopped before its result was saved".to_owned()),
        recovery_verdict: Some("requireManualReview".to_owned()),
        recovery_resume_through: None,
        recovery_reason: Some("handlerStageTerminated".to_owned()),
    });
    vm.job_run.phase = datazen_ui::views::TransferRunPhase::Settled;
    vm.job_run.cancel_requested = true;
    vm.job_run.cancel_acknowledged = true;
    let rt = panel(vm);
    element(&rt, "data-transfer-result");
    element(&rt, "data-transfer-job-verdict");
    element(&rt, "data-transfer-job-recovery-verdict");
    element(&rt, "data-transfer-job-recovery-reason");
    element(&rt, "data-transfer-job-error");
    assert!(!has_key(&rt, "data-transfer-result-seam"));
    assert!(rt.state.reconcile_pending());
    assert!(rt.state.job_run.verdict().unwrap().requires_reconcile);
}

#[test]
fn result_step_routes_the_shared_panel_re_review_action() {
    let mut vm = DataTransferWindowVm::default();
    vm.step = WizardStep::Result;
    vm.job_run
        .fail_apply("PlanAlreadyConsumed: re-review this transfer");
    let mut rt = panel(vm);
    element(&rt, "data-transfer-job-failure");
    let (x, y) = rt
        .find("data-transfer-job-re-review")
        .expect("the shared failure notice exposes re-review");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.step, WizardStep::Mapping);
    assert_eq!(
        rt.state.job_run.phase,
        datazen_ui::views::TransferRunPhase::Idle
    );
    assert!(rt.state.job_run.last_failure().is_none());
}

#[test]
fn cancel_during_apply_admission_does_not_assume_the_prepare_id() {
    let mut vm = DataTransferWindowVm::default();
    vm.step = WizardStep::Preview;
    vm.preview = Some(TransferPreviewVm {
        can_execute: true,
        ..Default::default()
    });
    vm.job_run
        .finish_prepare(datazen_ui::views::TransferPrepareJobViewVm {
            job_id: "p1".to_owned(),
            kind: "dataTransferPrepare".to_owned(),
            state: datazen_ui::views::JobState::Succeeded,
            effect_outcome: Some("completed".to_owned()),
            plan_id: "plan-1".to_owned(),
            plan_digest: "digest-1".to_owned(),
            plan_version: 1,
            handler_version: 1,
            checkpoint_version: 1,
            selection_revision: 1,
            expires_at: String::new(),
            can_execute: true,
            block_reason: None,
            review: TransferPreviewVm::default(),
        });
    assert_eq!(vm.job_run.cancel_target_job_id(), Some("p1"));
    vm.job_run.begin_apply().unwrap();
    vm.begin_execute(5);
    assert!(vm.executing);
    assert_eq!(
        vm.execute_progress,
        t("transfer.executingProgress").replace("{count}", "5")
    );
    assert_eq!(vm.job_run.cancel_target_job_id(), None);
    assert_eq!(vm.job_run.begin_cancel(), None);
    assert!(vm.job_run.cancel_requested);
    assert!(vm.job_run.cancel_unknown_job);
    assert!(!vm.job_run.cancel_acknowledged);
    vm.handle_cancel(true, false);
    assert!(vm.preview.is_some());
    assert_eq!(vm.step, WizardStep::Preview);
}

#[test]
fn acknowledged_cancel_before_apply_invalidates_the_review() {
    let mut vm = DataTransferWindowVm::default();
    vm.step = WizardStep::Preview;
    vm.preview = Some(TransferPreviewVm {
        can_execute: true,
        ..Default::default()
    });
    vm.handle_cancel(false, true);
    assert!(vm.preview.is_none());
    assert!(vm.execute_stale_plan());
    assert_eq!(vm.step, WizardStep::Mapping);
    assert!(!vm.can_execute());
}

#[test]
fn transfer_hydration_keeps_a_pending_verification_when_refresh_fails() {
    use datazen_ui::hooks::{
        migration_job_hydration_helpers::{
            EffectOutcome, JobState, MigrationJobHydration, MigrationJobViewVm, MigrationWindow,
        },
        use_migration_job_hydration::UseMigrationJobHydration,
    };
    let unresolved = MigrationJobViewVm {
        job_id: "transfer-apply-1".to_owned(),
        kind: "dataTransferApply".to_owned(),
        state: JobState::Failed,
        stage: None,
        execution_ids: vec![],
        artifact_ids: vec![],
        created_at: 1,
        updated_at: 2,
        effect_outcome: Some(EffectOutcome::Unknown),
        cancel_requested: false,
        pending_verification_reason: Some("outcomeUnknown".into()),
        error: None,
        progress: Default::default(),
    };
    let mut hook = UseMigrationJobHydration::new(MigrationWindow::DataTransfer);
    let effects = hook.on_hydrated(MigrationJobHydration {
        jobs: vec![unresolved.clone()],
        terminal_jobs: vec![unresolved.clone()],
        verification_jobs: vec![unresolved.clone()],
        active_jobs: vec![],
    });
    assert!(effects.is_empty());
    hook.on_hydration_error("hydration failed".to_owned());
    assert_eq!(hook.hydration_error(), Some("hydration failed"));
    assert_eq!(
        hook.hydration().unwrap().verification_jobs,
        vec![unresolved]
    );
    assert!(hook
        .on_hydrated(MigrationJobHydration::default())
        .is_empty());
    assert!(hook.hydration_error().is_none());
    assert!(hook.hydration().unwrap().verification_jobs.is_empty());
}

#[test]
fn every_key_the_window_asks_for_exists() {
    // The chrome title and the buttons' labels resolve (React 1081 and
    // the footer's labels).
    for key in [
        "common.dataTransfer",
        "transfer.back",
        "transfer.next",
        "transfer.execute",
        "transfer.cancel",
        "transfer.error",
        "common.ok",
        "migration.verdict.rereview",
        "migration.cancel.unknownJob",
    ] {
        assert!(datazen_ui::i18n::has(key), "the window asks for {key}");
    }
    let _ = t("common.dataTransfer");
}
