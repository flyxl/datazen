//! T148 independent audit (tester): fresh vectors the coder suite does not
//! cover — the partial banner matrix, the empty-string hydration error,
//! exact native counters beyond 2^53 and absent versus zero in
//! the mounted row, the raw wire-state label table, the row's
//! justify-between geometry (order of the parts by x position), and the
//! light theme.

use rune::{Cx, El, Env, Runtime, col};

use datazen_ui::i18n::t;
use datazen_ui::views::{
    DataSyncJobStatusPanel, JobRecoveryVerdict, JobState, durable_job_state_label,
};
use datazen_ui_api::native_data_sync::ApplyJobReceipt;
#[path = "common/sync_receipt_panel.rs"]
mod panel_fixture;
use panel_fixture::PanelFixture;

fn env(dark: bool) -> Env {
    Env {
        system_dark: dark,
        scale: 1.0,
    }
}

fn details(job_id: &str, state: JobState, verdict: Option<JobRecoveryVerdict>) -> ApplyJobReceipt {
    ApplyJobReceipt {
        id: job_id.to_owned(),
        kind: "dataSyncApply".to_owned(),
        state,
        cancel_requested: false,
        committed: Some(3),
        recovery_verdict: verdict,
        state_version: Some(1),
        recovery_evidence: None,
    }
}

#[derive(Default)]
struct Scene {
    vm: PanelFixture,
    dark: bool,
    verifies: Vec<(String, Option<u64>)>,
    cancels: Vec<String>,
}

fn view(scene: &Scene, _cx: &mut Cx<Scene>) -> El {
    col().w_full().h_full().child(
        DataSyncJobStatusPanel::<Scene>::new(scene.vm.view())
            .on_verify_recovery(|state: &mut Scene, id, version| state.verifies.push((id, version)))
            .on_cancel_job(|state: &mut Scene, id| state.cancels.push(id))
            .build(scene.dark),
    )
}

fn mount(scene: Scene, size: (f32, f32)) -> Runtime<Scene> {
    let dark = scene.dark;
    let mut rt = Runtime::new(scene, view, size, env(dark));
    rt.frame(0.0);
    rt
}

fn has_key<S>(rt: &Runtime<S>, key: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn text_of<S>(rt: &Runtime<S>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .and_then(|e| e.text)
        .unwrap_or_default()
}

fn rect_of<S>(rt: &Runtime<S>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .map(|e| e.rect)
        .unwrap_or_else(|| panic!("{key} is laid out"))
}

// ---- the partial banner matrix ----

#[test]
fn hydration_error_alone_mounts_one_banner_and_no_list() {
    let vm = PanelFixture {
        hydration_error: Some("store poisoned".to_owned()),
        ..PanelFixture::default()
    };
    let rt = mount(Scene::with_vm(vm), (960.0, 640.0));
    assert!(!has_key(&rt, "data-sync-pending-hint"));
    assert!(has_key(&rt, "data-sync-hydration-error"));
    assert_eq!(
        text_of(&rt, "data-sync-hydration-error-text"),
        "store poisoned"
    );
    assert!(!has_key(&rt, "data-sync-not-executed-hint"));
    assert!(!has_key(&rt, "data-sync-job-history"));
}

#[test]
fn counts_without_jobs_mount_banners_but_no_list() {
    let vm = PanelFixture {
        pending_verification_count: 1,
        not_executed_count: 3,
        ..PanelFixture::default()
    };
    let rt = mount(Scene::with_vm(vm), (960.0, 640.0));
    assert!(has_key(&rt, "data-sync-pending-hint"));
    assert!(!has_key(&rt, "data-sync-hydration-error"));
    assert!(has_key(&rt, "data-sync-not-executed-hint"));
    assert!(!has_key(&rt, "data-sync-job-history"));
}

#[test]
fn an_empty_hydration_error_string_is_falsy_and_renders_nothing() {
    let vm = PanelFixture {
        hydration_error: Some(String::new()),
        ..PanelFixture::default()
    };
    let rt = mount(Scene::with_vm(vm), (960.0, 640.0));
    assert!(
        !has_key(&rt, "data-sync-hydration-error"),
        "React's `hydrationError ?` hides the empty string like null"
    );
}

// ---- exact typed receipt counts at the actual display boundary ----

#[test]
fn large_domain_and_progress_counts_render_without_float_rounding() {
    let precise = 9_007_199_254_740_993u64;
    let mut domain = details("j-domain", JobState::Succeeded, None);
    domain.committed = Some(precise);
    let mut progress = details(
        "j-progress",
        JobState::Running,
        Some(JobRecoveryVerdict::PendingVerification),
    );
    progress.committed = Some(u64::MAX);
    progress.state_version = Some(9_007_199_254_740_995);
    assert_eq!(domain.committed, Some(precise));
    assert_eq!(progress.committed, Some(u64::MAX));
    for (w, h) in [(880.0, 600.0), (960.0, 640.0)] {
        let mut rt = mount(
            Scene::with_vm(PanelFixture {
                durable_jobs: vec![domain.clone(), progress.clone()],
                ..Default::default()
            }),
            (w, h),
        );
        for (id, expected) in [("j-domain", precise), ("j-progress", u64::MAX)] {
            assert_eq!(
                text_of(&rt, &format!("data-sync-durable-job-{id}-committed")),
                format!("{}: {expected}", t("migration.verdict.committedRows"))
            );
        }
        let base = "data-sync-durable-job-j-progress";
        let committed = rect_of(&rt, &format!("{base}-committed"));
        let verify = rect_of(&rt, "data-sync-verify-recovery-j-progress");
        let cancel = rect_of(&rt, "data-sync-cancel-job-j-progress");
        assert!(
            committed[0] + committed[2] <= verify[0] + 0.5,
            "exact count must not overlap the recovery button: {committed:?}, {verify:?}"
        );
        assert!(
            verify[0] + verify[2] <= cancel[0] + 0.5 && cancel[0] + cancel[2] <= w + 0.5,
            "both actions remain visible: {verify:?}, {cancel:?}"
        );
        let row = rect_of(&rt, base);
        let history = rect_of(&rt, "data-sync-job-history");
        assert!(
            row[0] >= history[0] - 0.5 && row[0] + row[2] <= history[0] + history[2] + 0.5,
            "the row stays inside the actual scroll viewport: {row:?}, {history:?}"
        );
        assert!(
            cancel[0] + cancel[2] <= row[0] + row[2] + 0.5,
            "cancel cannot extend outside its row: {cancel:?}, {row:?}"
        );
        for key in [
            "data-sync-verify-recovery-j-progress",
            "data-sync-cancel-job-j-progress",
        ] {
            let rect = rect_of(&rt, key);
            let x = rect[0] + rect[2] / 2.0;
            let y = rect[1] + rect[3] / 2.0;
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.0);
        }
        assert_eq!(rt.state.verifies.len(), 1);
        assert_eq!(
            rt.state.verifies[0],
            ("j-progress".to_owned(), progress.state_version)
        );
        assert_eq!(rt.state.vm.durable_jobs[1], progress);
        assert_eq!(
            text_of(&rt, "data-sync-durable-job-j-progress-committed"),
            format!("{}: {}", t("migration.verdict.committedRows"), u64::MAX)
        );
        assert_eq!(rt.state.cancels, ["j-progress".to_owned()]);
    }
}

#[test]
fn missing_committed_count_is_not_displayed_as_a_known_zero() {
    let mut absent = details("j-absent", JobState::Queued, None);
    absent.committed = None;
    let mut zero = details("j-zero", JobState::Succeeded, None);
    zero.committed = Some(0);
    assert_eq!(absent.committed, None);
    assert_eq!(zero.committed, Some(0));
    let rt = mount(
        Scene::with_vm(PanelFixture {
            durable_jobs: vec![absent, zero],
            ..Default::default()
        }),
        (960.0, 640.0),
    );
    for (id, expected) in [("j-absent", "—"), ("j-zero", "0")] {
        assert_eq!(
            text_of(&rt, &format!("data-sync-durable-job-{id}-committed")),
            format!("{}: {expected}", t("migration.verdict.committedRows"))
        );
    }
}

// ---- the raw wire-state label table ----

#[test]
fn the_five_wire_states_print_verbatim_without_a_receipt() {
    for (state, wire) in [
        (JobState::Queued, "queued"),
        (JobState::Running, "running"),
        (JobState::Succeeded, "succeeded"),
        (JobState::Failed, "failed"),
        (JobState::Cancelled, "cancelled"),
    ] {
        let d = details("j", state, None);
        assert_eq!(durable_job_state_label(&d), wire);
        assert_eq!(d.committed, Some(3));
    }
}

// ---- row part order by geometry (justify-between) ----

#[test]
fn row_parts_keep_the_react_dom_order_left_to_right() {
    let vm = PanelFixture {
        durable_jobs: vec![details(
            "j-order",
            JobState::Running,
            Some(JobRecoveryVerdict::PendingVerification),
        )],
        ..PanelFixture::default()
    };
    let rt = mount(Scene::with_vm(vm), (960.0, 640.0));
    let base = "data-sync-durable-job-j-order";
    let kind_x = rect_of(&rt, &format!("{base}-kind"))[0];
    let state_x = rect_of(&rt, &format!("{base}-state"))[0];
    let committed_x = rect_of(&rt, &format!("{base}-committed"))[0];
    let verify_x = rect_of(&rt, "data-sync-verify-recovery-j-order")[0];
    let cancel_x = rect_of(&rt, "data-sync-cancel-job-j-order")[0];
    assert!(
        kind_x <= state_x
            && state_x <= committed_x
            && committed_x <= verify_x
            && verify_x <= cancel_x,
        "kind {kind_x} <= state {state_x} <= committed {committed_x} <= verify {verify_x} <= cancel {cancel_x}"
    );
    // The three spans and the two buttons are all vertically centered on
    // the same row (items-center).
    let row_h = rect_of(&rt, base)[3];
    let row_y = rect_of(&rt, base)[1];
    for part_x_key in [
        format!("{base}-kind"),
        format!("{base}-state"),
        format!("{base}-committed"),
    ] {
        let [x, y, w, h] = rect_of(&rt, &part_x_key);
        assert!(
            y >= row_y - 0.5 && y + h <= row_y + row_h + 0.5,
            "{part_x_key} stays inside the row: x={x} y={y}"
        );
    }
}

// ---- five rows render one after another ----

#[test]
fn five_rows_stack_in_job_order() {
    let vm = PanelFixture {
        durable_jobs: (0..5)
            .map(|i| details(&format!("j-{i}"), JobState::Succeeded, None))
            .collect(),
        ..PanelFixture::default()
    };
    let rt = mount(Scene::with_vm(vm), (960.0, 640.0));
    let mut last_y = -1.0;
    for i in 0..5 {
        let key = format!("data-sync-durable-job-j-{i}");
        let y = rect_of(&rt, &key)[1];
        assert!(y >= last_y, "{key} at y={y} follows y={last_y}");
        last_y = y;
    }
}

// ---- light theme ----

#[test]
fn the_light_theme_mounts_the_same_tree() {
    let vm = PanelFixture {
        pending_verification_count: 1,
        durable_jobs: vec![details(
            "j-light",
            JobState::Running,
            Some(JobRecoveryVerdict::PendingVerification),
        )],
        ..PanelFixture::default()
    };
    let mut scene = Scene::with_vm(vm);
    scene.dark = false;
    let rt = mount(scene, (960.0, 640.0));
    assert!(has_key(&rt, "data-sync-job-status-panel"));
    assert!(has_key(&rt, "data-sync-pending-hint"));
    assert!(has_key(&rt, "data-sync-job-history"));
    assert!(has_key(&rt, "data-sync-verify-recovery-j-light"));
    assert!(has_key(&rt, "data-sync-cancel-job-j-light"));
}

impl Scene {
    fn with_vm(vm: PanelFixture) -> Self {
        Self {
            vm,
            dark: true,
            ..Self::default()
        }
    }
}
