//! T148: `windows/data-sync/DataSyncJobStatusPanel.tsx` port — the exact
//! native-counter semantics, the recovery-verdict label branches, the committed
//! fallback chain, the conditional banners / history list, the button
//! mounts + disabled logic + callbacks, and window-width geometry.

use rune::{Cx, El, Env, Runtime, col};

use datazen_ui::i18n::{has, t};
use datazen_ui::views::{
    DataSyncJobStatusPanel, JobRecoveryVerdict, JobState, durable_job_state_label,
};
use datazen_ui_api::native_data_sync::ApplyJobReceipt;
#[path = "common/sync_receipt_panel.rs"]
mod panel_fixture;
use panel_fixture::PanelFixture;

const PREFIX: &str = "data-sync";
const JOB_ID: &str = "sync-job-1";

fn env(dark: bool) -> Env {
    Env {
        system_dark: dark,
        scale: 1.0,
    }
}

fn details(
    job_id: &str,
    state: JobState,
    verdict: Option<JobRecoveryVerdict>,
    committed: Option<u64>,
) -> ApplyJobReceipt {
    ApplyJobReceipt {
        id: job_id.to_owned(),
        kind: "dataSyncApply".to_owned(),
        state,
        cancel_requested: false,
        committed: Some(committed.unwrap_or(7)),
        recovery_verdict: verdict,
        state_version: Some(1),
        recovery_evidence: None,
    }
}

#[derive(Default)]
struct Scene {
    vm: PanelFixture,
    verify: Vec<(String, Option<u64>)>,
    cancels: Vec<String>,
    dark: bool,
}

impl Scene {
    fn with(vm: PanelFixture) -> Self {
        Self {
            vm,
            dark: true,
            ..Self::default()
        }
    }
}

fn view(scene: &Scene, _cx: &mut Cx<Scene>) -> El {
    col().w_full().h_full().child(
        DataSyncJobStatusPanel::<Scene>::new(scene.vm.view())
            .on_verify_recovery(|s: &mut Scene, id, version| s.verify.push((id, version)))
            .on_cancel_job(|s: &mut Scene, j| s.cancels.push(j))
            .build(scene.dark),
    )
}

fn view_without_callbacks(scene: &Scene, _cx: &mut Cx<Scene>) -> El {
    col()
        .w_full()
        .h_full()
        .child(DataSyncJobStatusPanel::<Scene>::new(scene.vm.view()).build(scene.dark))
}

fn mount(scene: Scene, size: (f32, f32)) -> Runtime<Scene> {
    let dark = scene.dark;
    let mut rt = Runtime::new(scene, view, size, env(dark));
    rt.frame(0.0);
    rt
}

fn maybe<S>(rt: &Runtime<S>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn has_key<S>(rt: &Runtime<S>, key: &str) -> bool {
    maybe(rt, key).is_some()
}

fn text_of<S>(rt: &Runtime<S>, key: &str) -> String {
    maybe(rt, key).and_then(|e| e.text).unwrap_or_default()
}

/// A kit button's accessible label: the button element itself carries it
/// (`ElementInfo.label`).
fn label_of<S>(rt: &Runtime<S>, key: &str) -> String {
    maybe(rt, key)
        .and_then(|e| e.label)
        .unwrap_or_else(|| panic!("{key} has a label"))
}

fn click<S>(rt: &mut Runtime<S>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is laid out"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

fn row_key(job_id: &str) -> String {
    format!("data-sync-durable-job-{job_id}")
}

fn assert_no_horizontal_overflow<S>(rt: &Runtime<S>, w: f32, h: f32, label: &str) {
    let mut outside = Vec::new();
    for e in rt.elements() {
        let Some(key) = e.key.as_deref() else {
            continue;
        };
        if !key.starts_with(PREFIX) {
            continue;
        }
        let [x, _y, ew, _eh] = e.rect;
        if x < -0.5 || x + ew > w + 0.5 {
            outside.push(format!("{key} {:?}", e.rect));
        }
    }
    assert!(
        outside.is_empty(),
        "{label}: {} node(s) out of {w}x{h}: {outside:?}",
        outside.len()
    );
}

#[test]
fn recovery_verdict_round_trips_the_wire_spellings() {
    for verdict in [
        JobRecoveryVerdict::NotExecuted,
        JobRecoveryVerdict::PendingVerification,
        JobRecoveryVerdict::ResumeAfterVerify,
        JobRecoveryVerdict::Reject,
        JobRecoveryVerdict::RequireManualReview,
    ] {
        assert_eq!(
            JobRecoveryVerdict::from_str(verdict.as_str()),
            Some(verdict)
        );
    }
    assert_eq!(JobRecoveryVerdict::from_str("settled"), None);
    assert_eq!(JobRecoveryVerdict::from_str(""), None);
}

// ---- pure helpers: the label and committed chains ----

#[test]
fn state_label_prefers_the_two_named_verdicts() {
    assert!(has("migrationJob.notExecutedJob"));
    assert!(has("migrationJob.pendingVerificationHint"));
    let mut d = details(JOB_ID, JobState::Succeeded, None, None);
    assert_eq!(durable_job_state_label(&d), "succeeded");
    d.recovery_verdict = Some(JobRecoveryVerdict::NotExecuted);
    assert_eq!(
        durable_job_state_label(&d),
        t("migrationJob.notExecutedJob")
    );
    d.recovery_verdict = Some(JobRecoveryVerdict::PendingVerification);
    assert_eq!(
        durable_job_state_label(&d),
        t("migrationJob.pendingVerificationHint")
    );
}

#[test]
fn state_label_falls_through_for_the_other_verdicts() {
    for verdict in [
        JobRecoveryVerdict::ResumeAfterVerify,
        JobRecoveryVerdict::Reject,
        JobRecoveryVerdict::RequireManualReview,
    ] {
        let d = details(JOB_ID, JobState::Failed, Some(verdict), None);
        assert_eq!(durable_job_state_label(&d), "failed");
    }
}

#[test]
fn committed_is_absent_when_authoritative_receipt_does_not_report_it() {
    let mut d = details(JOB_ID, JobState::Succeeded, None, None);
    d.committed = None;
    let rt = mount(
        Scene::with(PanelFixture {
            durable_jobs: vec![d],
            ..Default::default()
        }),
        (960.0, 640.0),
    );
    assert_eq!(
        text_of(&rt, &format!("{}-committed", row_key(JOB_ID))),
        format!("{}: —", t("migration.verdict.committedRows"))
    );
}

// ---- mounted rendering ----

#[test]
fn empty_state_mounts_only_the_root() {
    let rt = mount(Scene::with(PanelFixture::default()), (960.0, 640.0));
    assert!(has_key(&rt, "data-sync-job-status-panel"));
    assert!(!has_key(&rt, "data-sync-pending-hint"));
    assert!(!has_key(&rt, "data-sync-hydration-error"));
    assert!(!has_key(&rt, "data-sync-not-executed-hint"));
    assert!(!has_key(&rt, "data-sync-job-history"));
}

#[test]
fn banners_mount_on_their_own_truthiness() {
    let vm = PanelFixture {
        pending_verification_count: 2,
        hydration_error: Some("job list unreadable".to_owned()),
        not_executed_count: 1,
        ..PanelFixture::default()
    };
    let rt = mount(Scene::with(vm), (960.0, 640.0));
    assert!(has("migrationJob.pendingVerificationHint"));
    assert!(has("migrationJob.notExecutedHint"));
    assert_eq!(
        text_of(&rt, "data-sync-pending-hint-text"),
        t("migrationJob.pendingVerificationHint")
    );
    assert_eq!(
        text_of(&rt, "data-sync-hydration-error-text"),
        "job list unreadable"
    );
    assert_eq!(
        text_of(&rt, "data-sync-not-executed-hint-text"),
        t("migrationJob.notExecutedHint")
    );
}

#[test]
fn history_mounts_only_with_durable_jobs_and_caps_at_five() {
    let mut vm = PanelFixture::default();
    vm.durable_jobs = (0..6)
        .map(|i| details(&format!("job-{i}"), JobState::Succeeded, None, None))
        .collect();
    let rt = mount(Scene::with(vm), (960.0, 640.0));
    assert!(has_key(&rt, "data-sync-job-history"));
    for i in 0..5 {
        assert!(has_key(&rt, &row_key(&format!("job-{i}"))));
    }
    assert!(
        !has_key(&rt, &row_key("job-5")),
        "slice(0, 5): the sixth job never renders"
    );
}

#[test]
fn active_receipt_precedes_borrowed_history_and_shares_the_five_row_cap() {
    let vm = PanelFixture {
        active_job: Some(details("active", JobState::Running, None, None)),
        durable_jobs: (0..6)
            .map(|i| details(&format!("job-{i}"), JobState::Succeeded, None, None))
            .collect(),
        ..Default::default()
    };
    let borrowed = vm.view();
    assert!(std::ptr::eq(
        borrowed.active_job.unwrap(),
        vm.active_job.as_ref().unwrap()
    ));
    assert!(std::ptr::eq(
        borrowed.durable_jobs.as_ptr(),
        vm.durable_jobs.as_ptr()
    ));
    let rt = mount(Scene::with(vm), (960.0, 640.0));
    let active = maybe(&rt, &row_key("active")).expect("active row");
    for i in 0..4 {
        let history = maybe(&rt, &row_key(&format!("job-{i}"))).expect("history row");
        assert!(active.rect[1] <= history.rect[1]);
    }
    assert!(!has_key(&rt, &row_key("job-4")));
    assert!(!has_key(&rt, &row_key("job-5")));
    assert!(has_key(&rt, "data-sync-cancel-job-active"));
}

#[test]
fn row_renders_kind_state_and_committed_count() {
    let vm = PanelFixture {
        durable_jobs: vec![details(JOB_ID, JobState::Succeeded, None, Some(42))],
        ..PanelFixture::default()
    };
    let rt = mount(Scene::with(vm), (960.0, 640.0));
    let row = row_key(JOB_ID);
    assert_eq!(text_of(&rt, &format!("{row}-kind")), "dataSyncApply");
    assert_eq!(text_of(&rt, &format!("{row}-state")), "succeeded");
    assert_eq!(
        text_of(&rt, &format!("{row}-committed")),
        format!("{}: 42", t("migration.verdict.committedRows"))
    );
    assert!(has("migration.verdict.committedRows"));
}

#[test]
fn row_state_label_renders_the_verdict_texts() {
    let vm = PanelFixture {
        durable_jobs: vec![
            details(
                "j-notexec",
                JobState::Succeeded,
                Some(JobRecoveryVerdict::NotExecuted),
                None,
            ),
            details(
                "j-pending",
                JobState::Succeeded,
                Some(JobRecoveryVerdict::PendingVerification),
                None,
            ),
        ],
        ..PanelFixture::default()
    };
    let rt = mount(Scene::with(vm), (960.0, 640.0));
    assert_eq!(
        text_of(&rt, &format!("{}-state", row_key("j-notexec"))),
        t("migrationJob.notExecutedJob")
    );
    assert_eq!(
        text_of(&rt, &format!("{}-state", row_key("j-pending"))),
        t("migrationJob.pendingVerificationHint")
    );
}

// ---- button mounts, disabled logic, callbacks ----

#[test]
fn verify_recovery_button_mounts_only_for_pending_verification() {
    let vm = PanelFixture {
        durable_jobs: vec![
            details(
                "j-pending",
                JobState::Succeeded,
                Some(JobRecoveryVerdict::PendingVerification),
                None,
            ),
            details(
                "j-notexec",
                JobState::Succeeded,
                Some(JobRecoveryVerdict::NotExecuted),
                None,
            ),
            details("j-none", JobState::Succeeded, None, None),
        ],
        ..PanelFixture::default()
    };
    let rt = mount(Scene::with(vm), (960.0, 640.0));
    assert!(has_key(&rt, "data-sync-verify-recovery-j-pending"));
    assert!(!has_key(&rt, "data-sync-verify-recovery-j-notexec"));
    assert!(!has_key(&rt, "data-sync-verify-recovery-j-none"));
}

#[test]
fn cancel_button_mounts_only_while_queued_or_running() {
    let vm = PanelFixture {
        durable_jobs: vec![
            details("j-queued", JobState::Queued, None, None),
            details("j-running", JobState::Running, None, None),
            details("j-succeeded", JobState::Succeeded, None, None),
            details("j-failed", JobState::Failed, None, None),
        ],
        ..PanelFixture::default()
    };
    let rt = mount(Scene::with(vm), (960.0, 640.0));
    assert!(has_key(&rt, "data-sync-cancel-job-j-queued"));
    assert!(has_key(&rt, "data-sync-cancel-job-j-running"));
    assert!(!has_key(&rt, "data-sync-cancel-job-j-succeeded"));
    assert!(!has_key(&rt, "data-sync-cancel-job-j-failed"));
}

#[test]
fn verify_recovery_press_carries_exact_id_and_version() {
    let mut receipt = details(
        JOB_ID,
        JobState::Succeeded,
        Some(JobRecoveryVerdict::PendingVerification),
        Some(42),
    );
    receipt.state_version = Some(9_007_199_254_740_995);
    let vm = PanelFixture {
        durable_jobs: vec![receipt.clone()],
        ..Default::default()
    };
    let mut rt = mount(Scene::with(vm), (960.0, 640.0));
    click(&mut rt, "data-sync-verify-recovery-sync-job-1");
    assert_eq!(
        rt.state.verify,
        [(receipt.id.clone(), receipt.state_version)]
    );
    // Only the exact action identity is captured, the original receipt and its
    // resolved counter/verdict remain unchanged in the actual owning state.
    assert_eq!(rt.state.vm.durable_jobs[0], receipt);
    assert_eq!(
        text_of(&rt, &format!("{}-committed", row_key(JOB_ID))),
        format!("{}: 42", t("migration.verdict.committedRows"))
    );
    assert_eq!(
        text_of(&rt, &format!("{}-state", row_key(JOB_ID))),
        t("migrationJob.pendingVerificationHint")
    );
}

#[test]
fn cancel_press_carries_the_job_id() {
    let vm = PanelFixture {
        durable_jobs: vec![details(JOB_ID, JobState::Running, None, None)],
        ..PanelFixture::default()
    };
    let mut rt = mount(Scene::with(vm), (960.0, 640.0));
    click(&mut rt, "data-sync-cancel-job-sync-job-1");
    assert_eq!(rt.state.cancels, vec![JOB_ID.to_owned()]);
}

#[test]
fn verifying_job_disables_the_button_and_swaps_the_label() {
    let vm = PanelFixture {
        durable_jobs: vec![details(
            JOB_ID,
            JobState::Succeeded,
            Some(JobRecoveryVerdict::PendingVerification),
            None,
        )],
        verifying_recovery_job: Some(JOB_ID.to_owned()),
        ..PanelFixture::default()
    };
    let mut rt = mount(Scene::with(vm), (960.0, 640.0));
    assert!(has("migrationJob.verifyingRecovery"));
    assert!(has("migrationJob.verifyRecovery"));
    assert_eq!(
        label_of(&rt, "data-sync-verify-recovery-sync-job-1"),
        t("migrationJob.verifyingRecovery")
    );
    click(&mut rt, "data-sync-verify-recovery-sync-job-1");
    assert!(
        rt.state.verify.is_empty(),
        "the button is disabled while the verify is in flight"
    );
}

#[test]
fn verifying_a_different_job_leaves_the_button_enabled() {
    let vm = PanelFixture {
        durable_jobs: vec![details(
            JOB_ID,
            JobState::Succeeded,
            Some(JobRecoveryVerdict::PendingVerification),
            None,
        )],
        verifying_recovery_job: Some("another-job".to_owned()),
        ..PanelFixture::default()
    };
    let mut rt = mount(Scene::with(vm), (960.0, 640.0));
    assert_eq!(
        label_of(&rt, "data-sync-verify-recovery-sync-job-1"),
        t("migrationJob.verifyRecovery")
    );
    click(&mut rt, "data-sync-verify-recovery-sync-job-1");
    assert_eq!(rt.state.verify.len(), 1);
}

#[test]
fn cancel_requested_disables_the_button_and_swaps_the_label() {
    let mut d = details(JOB_ID, JobState::Running, None, None);
    d.cancel_requested = true;
    let vm = PanelFixture {
        durable_jobs: vec![d],
        ..PanelFixture::default()
    };
    let mut rt = mount(Scene::with(vm), (960.0, 640.0));
    assert!(has("migrationJob.cancellingJob"));
    assert!(has("migrationJob.cancelJob"));
    assert_eq!(
        label_of(&rt, "data-sync-cancel-job-sync-job-1"),
        t("migrationJob.cancellingJob")
    );
    click(&mut rt, "data-sync-cancel-job-sync-job-1");
    assert!(
        rt.state.cancels.is_empty(),
        "the button is disabled once the backend flagged the cancel"
    );
}

#[test]
fn cancelling_durable_job_disables_the_button_like_the_backend_flag() {
    let vm = PanelFixture {
        durable_jobs: vec![details(JOB_ID, JobState::Running, None, None)],
        cancelling_durable_job: Some(JOB_ID.to_owned()),
        ..PanelFixture::default()
    };
    let mut rt = mount(Scene::with(vm), (960.0, 640.0));
    assert_eq!(
        label_of(&rt, "data-sync-cancel-job-sync-job-1"),
        t("migrationJob.cancellingJob")
    );
    click(&mut rt, "data-sync-cancel-job-sync-job-1");
    assert!(rt.state.cancels.is_empty());
}

#[test]
fn missing_callbacks_leave_the_buttons_harmless() {
    let vm = PanelFixture {
        durable_jobs: vec![details(
            JOB_ID,
            JobState::Running,
            Some(JobRecoveryVerdict::PendingVerification),
            None,
        )],
        ..PanelFixture::default()
    };
    let dark = true;
    let mut rt = Runtime::new(
        Scene::with(vm),
        view_without_callbacks,
        (960.0, 640.0),
        env(dark),
    );
    rt.frame(0.0);
    click(&mut rt, "data-sync-verify-recovery-sync-job-1");
    click(&mut rt, "data-sync-cancel-job-sync-job-1");
    // No callbacks registered, no panic, no state change to observe.
}

// ---- geometry ----

#[test]
fn five_full_rows_fit_the_window_without_horizontal_overflow() {
    let mut vm = PanelFixture {
        pending_verification_count: 1,
        hydration_error: Some("hydration failed".to_owned()),
        not_executed_count: 1,
        ..PanelFixture::default()
    };
    vm.durable_jobs = (0..5)
        .map(|i| {
            details(
                &format!("job-{i}"),
                JobState::Running,
                Some(JobRecoveryVerdict::PendingVerification),
                Some(123456),
            )
        })
        .collect();
    for (w, h) in [(960.0, 640.0), (1440.0, 816.0)] {
        let rt = mount(Scene::with(vm.clone()), (w, h));
        assert_no_horizontal_overflow(&rt, w, h, "data-sync status panel");
    }
}
