//! Exercise the same window body as app::native_sync_window, including
//! the frame, controls, navigation guards and mounted overlay layer.

use super::{view, MigrationStep::*, NativeTool::*};
use crate::{
    i18n::t,
    native_transfer_state::{MigrationStep, NativeTool},
    AppState, Section,
};
use datazen_ui_api::{
    native_data_sync::{Comparison, Preview as SyncPreviewReview},
    native_transfer::{TransferCatalog, TransferChoice},
    AdapterJob, ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, TablePage,
};
use rune::{ChromeInsets, Cx, El, ElementInfo, Env, Runtime};

#[path = "wizard_transfer_tests.rs"]
mod transfer;

#[path = "wizard_schema_tests.rs"]
mod schema;

const DESIGN: (f32, f32) = (1440.0, 816.0);
const MINIMUM: (f32, f32) = (960.0, 640.0);

#[derive(Default)]
struct WindowAdapter {
    recovery_jobs: Option<std::rc::Rc<std::cell::RefCell<Vec<AdapterJob>>>>,
    schema_deploy: bool,
}
datazen_ui_api::default_desktop_ports!(WindowAdapter, except TransferPort);

impl datazen_ui_api::ports::ConnectionPort for WindowAdapter {
    fn list_connections(&mut self) -> std::result::Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}

impl datazen_ui_api::ports::TablePort for WindowAdapter {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> std::result::Result<TablePage, String> {
        panic!("the migration wizard must use its own catalog")
    }

    fn commit_cells(
        &mut self,
        _: &str,
        _: &[(u32, String, String)],
    ) -> std::result::Result<u32, String> {
        panic!("mounting the wizard must not write data")
    }
}

impl datazen_ui_api::ports::TransferPort for WindowAdapter {
    fn native_migration_engines(&self) -> datazen_ui_api::native_transfer::MigrationEngines {
        crate::native_transfer_state::engines::test_engines()
    }

    fn supports_native_transfer(&self) -> bool {
        true
    }

    fn supports_native_database_transfer(&self) -> bool {
        true
    }

    fn supports_native_schema_deploy(&self) -> bool {
        self.schema_deploy
    }

    fn supports_native_data_sync(&self) -> bool {
        true
    }

    fn supports_native_migration_history(&self) -> bool {
        true
    }

    fn supports_native_transfer_sql_file(&self) -> bool {
        true
    }
}

impl DesktopAdapter for WindowAdapter {
    fn begin_job(&mut self, job: AdapterJob) -> bool {
        if let Some(jobs) = &self.recovery_jobs {
            jobs.borrow_mut().push(job);
        } else {
            assert!(matches!(job, AdapterJob::ReadNativeMigrationHistory { .. }));
        }
        true
    }
}

fn catalog(id: &str) -> TransferCatalog {
    TransferCatalog {
        choice: TransferChoice {
            requested_scope: None,
            connection_id: id.into(),
            table: Some("t1".into()),
        },
        tables: vec!["t1".into(), "t2".into()],
        columns: vec!["id".into()],
        column_types: vec![],
        primary_keys: vec!["id".into()],
        identity: id.into(),
        read_only: false,
        sql_scope: None,
        scope_databases: vec![],
        scope_schemas: vec![],
    }
}

fn state(tool: NativeTool, step: MigrationStep) -> AppState {
    let mut state = AppState::default();
    state.desktop = Box::new(WindowAdapter::default());
    state.active = Section::Tools;
    let draft = &mut state.native_transfer;
    draft.tool = tool;
    draft.step = step;
    draft.source.install_import_catalog(Some(catalog("source")));
    draft.target.install_import_catalog(Some(catalog("target")));
    state
}

fn render(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let key = match s.native_transfer.tool {
        SyncPreview => "native-data-sync-window",
        SchemaDiff => "native-schema-diff-window",
        Transfer => "native-data-transfer-window",
    };
    let viewport = cx.layout_with(key, |rect| rect);
    view(s, key, viewport, ChromeInsets::default(), cx.system_dark())
}

fn mount(s: AppState, size: (f32, f32), dark: bool) -> Runtime<AppState> {
    let mut rt = Runtime::new(s, render, size, Env::new(dark, 1.0));
    for _ in 0..4 {
        rt.frame(1.0 / 60.0);
    }
    rt
}

fn node(rt: &Runtime<AppState>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn has(rt: &Runtime<AppState>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn has_text(rt: &Runtime<AppState>, text: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(text))
}

fn click(rt: &mut Runtime<AppState>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
}

#[test]
fn schema_window_has_live_title_help_stepper_and_status_geometry() {
    let rt = mount(state(SchemaDiff, Endpoints), DESIGN, false);
    assert_eq!(
        node(&rt, "native-schema-diff-window").rect,
        [0.0, 0.0, DESIGN.0, DESIGN.1]
    );
    assert_eq!(node(&rt, "schema-diff-window-chrome").rect[3], 40.0);
    assert_eq!(
        node(&rt, "schema-diff-window-title").text.as_deref(),
        Some(t("common.schemaDiff"))
    );
    let help = node(&rt, "schema-diff-help").rect;
    assert_eq!((help[2], help[3]), (24.0, 24.0));
    let footer = node(&rt, "schema-diff-status-bar").rect;
    assert_eq!(footer[3], 40.0);
    assert_eq!(footer[1] + footer[3], DESIGN.1);
    assert_eq!(node(&rt, "schema-diff-status-bar-left").rect[0], 16.0);
    for step in ["endpoints", "objects", "compare", "plan", "deploy"] {
        node(&rt, &format!("schema-diff-step-{step}"));
    }
    assert_eq!(node(&rt, "migration-wizard-content").rect[2], 672.0);
    let rt = mount(state(SchemaDiff, Objects), DESIGN, true);
    assert_eq!(node(&rt, "migration-wizard-content").rect[2], 672.0);
    node(&rt, "schema-diff-objects");
    node(&rt, "native-schema-compare");
    let rt = mount(state(SchemaDiff, Compare), DESIGN, true);
    assert_eq!(node(&rt, "migration-wizard-content").rect[2], 1152.0);
    node(&rt, "schema-diff-compare-row");
}

#[test]
fn sync_window_mounts_chrome_stepper_nav_and_status_bar() {
    let rt = mount(state(SyncPreview, Endpoints), DESIGN, true);
    node(&rt, "native-data-sync-window");
    node(&rt, "data-sync-window-chrome");
    assert_eq!(
        node(&rt, "data-sync-window-title").text.as_deref(),
        Some(t("common.dataSyncTitle"))
    );
    assert_eq!(
        node(&rt, "migration-history-open").label.as_deref(),
        Some(t("migrationHistory.open"))
    );
    node(&rt, "data-sync-progress-band");
    node(&rt, "data-sync-wizard-nav");
    node(&rt, "data-sync-status-bar");
    assert!(has_text(&rt, t("common.dataSync")));
}

fn reviewed_sync(step: MigrationStep) -> AppState {
    let mut s = state(SyncPreview, step);
    let form = &mut s.native_transfer.formal_sync;
    form.comparison = Some(Comparison {
        plan: "plan".into(),
        tables: vec![],
        incompatible: vec![],
        default_rows: vec![1, 2],
        apply_unavailable: None,
    });
    form.selected.extend([1, 2]);
    form.preview = Some(SyncPreviewReview {
        review: "review".into(),
        statements: vec![
            "DELETE FROM t1 WHERE id = 1".into(),
            "INSERT INTO t1 VALUES (2)".into(),
        ],
        inserts: 1,
        updates: 0,
        deletes: 1,
        apply_unavailable: None,
    });
    s
}

#[test]
fn each_sync_step_mounts_its_own_body() {
    for (step, key) in [
        (Endpoints, "data-sync-source-connection-field-trigger"),
        (Setup, "data-sync-setup"),
        (Objects, "data-sync-objects"),
        (Compare, "data-sync-compare"),
        (Preview, "data-sync-sql-preview"),
        (Result, "data-sync-result"),
    ] {
        let rt = mount(reviewed_sync(step), DESIGN, true);
        node(&rt, key);
        assert_eq!(has(&rt, "data-sync-preview-actions"), step == Preview);
        assert_eq!(has(&rt, "data-sync-execute"), step == Preview);
    }
}

#[test]
fn sync_preview_shows_the_selected_count_and_gates_execute_on_target_and_review() {
    let rt = mount(reviewed_sync(Preview), DESIGN, true);
    assert!(has_text(
        &rt,
        &t("sync.selectedRows").replace("{count}", "2")
    ));
    assert!(has_text(&rt, t("sync.deleteWillApply")));
    assert!(node(&rt, "data-sync-execute").focusable);
    assert!(!has(&rt, "data-sync-next"));

    let mut s = reviewed_sync(Preview);
    s.native_transfer.target.catalog.as_mut().unwrap().read_only = true;
    let rt = mount(s, DESIGN, true);
    assert!(has_text(&rt, t("sync.targetReadOnly")));
    assert!(!has_text(&rt, t("sync.deleteWillApply")));
    assert!(!node(&rt, "data-sync-execute").focusable);

    let mut s = reviewed_sync(Preview);
    s.native_transfer
        .formal_sync
        .preview
        .as_mut()
        .unwrap()
        .apply_unavailable = Some("No execution".into());
    let rt = mount(s, DESIGN, true);
    assert!(!node(&rt, "data-sync-execute").focusable);
}

#[test]
fn sync_narrow_layout_caps_the_step_column() {
    for (step, width) in [(Endpoints, 672.0), (Objects, 1152.0)] {
        let rt = mount(state(SyncPreview, step), DESIGN, true);
        let column = node(&rt, "migration-wizard-content").rect;
        assert!(
            (column[2] - width).abs() < 1.0,
            "unexpected column {column:?}"
        );
    }
}

#[test]
fn both_themes_mount_the_same_keys_inside_the_minimum_sync_window() {
    let mut previous = None;
    for dark in [true, false] {
        let rt = mount(state(SyncPreview, Compare), MINIMUM, dark);
        node(&rt, "data-sync-compare");
        let mut keys = Vec::new();
        for e in rt.elements() {
            let r = e.rect;
            assert!(
                r[0] >= -0.5 && r[1] >= -0.5 && r[0] + r[2] <= 960.5 && r[1] + r[3] <= 640.5,
                "{:?} out of the minimum window (dark={dark}) {r:?}",
                e.key
            );
            if !e.exiting {
                keys.extend(e.key);
            }
        }
        if let Some(expected) = previous.replace(keys.clone()) {
            assert_eq!(keys, expected);
        }
    }
}

#[test]
fn sync_next_and_back_move_between_real_steps() {
    let mut rt = mount(state(SyncPreview, Endpoints), DESIGN, true);
    assert!(!node(&rt, "data-sync-back").focusable);
    click(&mut rt, "data-sync-next");
    assert!(rt.state.native_transfer.step == Setup);
    node(&rt, "data-sync-setup");
    click(&mut rt, "data-sync-back");
    assert!(rt.state.native_transfer.step == Endpoints);
    node(&rt, "data-sync-source-connection-field-trigger");
}

#[test]
fn sync_history_button_opens_and_closes_the_dialog_on_the_same_runtime() {
    let mut rt = mount(state(SyncPreview, Endpoints), DESIGN, true);
    assert!(!has(&rt, "migration-run-history-dialog"));
    click(&mut rt, "migration-history-open");
    node(&rt, "migration-run-history-dialog");
    node(&rt, "migration-run-loading");
    click(&mut rt, "migration-run-history-dialog-close");
    node(&rt, "migration-history-open");
    assert!(!has(&rt, "migration-run-history-dialog"));
    assert!(rt.state.native_transfer.history.is_none());
}

#[test]
fn schema_plan_without_a_review_keeps_the_profile_picker_and_disables_deploy() {
    let rt = mount(state(SchemaDiff, Plan), DESIGN, false);
    node(&rt, "schema-diff-plan-root");
    node(&rt, "schema-diff-plan-actions");
    let picker = node(&rt, "schema-diff-profile-select-trigger").rect;
    assert_eq!(picker[2], 144.0);
    assert_eq!(picker[3], 36.0);
    let generate = node(&rt, "schema-diff-generate-plan").rect;
    assert_eq!(generate[0] - picker[0] - picker[2], 8.0);
    assert!(!node(&rt, "schema-diff-next").focusable);
    assert!(!has(&rt, "schema-diff-execute"));
    assert!(!has(&rt, "schema-diff-copy-sql"));
}

#[test]
fn sync_status_shows_the_exact_job_refresh_error() {
    let mut s = state(SyncPreview, Endpoints);
    s.native_transfer.sync_jobs_error = Some("恢复失败".into());
    let rt = mount(s, DESIGN, true);
    node(&rt, "data-sync-job-status-panel");
    assert_eq!(
        node(&rt, "data-sync-hydration-error-text").text.as_deref(),
        Some("恢复失败")
    );
    assert_eq!(
        node(&rt, "data-sync-window-title").text.as_deref(),
        Some("数据同步 - DataZen")
    );
}

#[test]
fn sync_delete_requires_explicit_approval_after_cancelling_and_reopening() {
    let mut rt = mount(state(SyncPreview, Setup), DESIGN, true);
    click(&mut rt, "data-sync-delete");
    node(&rt, "data-sync-enable-delete-dialog");
    click(&mut rt, "data-sync-enable-delete-cancel");
    assert!(!rt.state.native_transfer.profiles.sync_options.delete);
    assert!(!has(&rt, "data-sync-enable-delete-dialog"));
    click(&mut rt, "data-sync-delete");
    node(&rt, "data-sync-enable-delete-dialog");
    click(&mut rt, "data-sync-enable-delete-confirm");
    assert!(rt.state.native_transfer.profiles.sync_options.delete);
    assert!(!has(&rt, "data-sync-enable-delete-dialog"));
}

#[test]
fn sync_recovery_button_uses_exact_receipt_version_and_selected_namespace_then_retires_review() {
    use datazen_ui_api::{
        native_data_sync::{ApplyJobReceipt, JobRecoveryVerdict, RecoveryEndpoint, RecoveryEvidence, Request, Response},
        AdapterDelivery, JobState,
    };
    let mut s = reviewed_sync(Preview);
    let requests = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    s.desktop = Box::new(WindowAdapter { recovery_jobs: Some(requests.clone()), ..WindowAdapter::default() });
    // Select only the two namespaces, with no table required for recovery.
    for side in [&mut s.native_transfer.source, &mut s.native_transfer.target] {
        side.catalog.as_mut().unwrap().choice.table = None;
    }
    let receipt = ApplyJobReceipt {
        id: "restart-candidate".into(), kind: "dataSyncApply".into(), state: JobState::Failed,
        committed: Some(9_007_199_254_740_993), cancel_requested: false,
        state_version: Some(9_007_199_254_740_995),
        recovery_verdict: Some(JobRecoveryVerdict::PendingVerification),
        recovery_evidence: None,
    };
    let mut not_executed = receipt.clone();
    not_executed.id = "queued-before-restart".into();
    not_executed.recovery_verdict = Some(JobRecoveryVerdict::NotExecuted);
    s.deliver_host_job(AdapterDelivery::NativeDataSyncJobsRead(Ok(vec![receipt.clone(), not_executed])));
    let expected_source = RecoveryEndpoint::from(s.native_transfer.source.catalog.as_ref().unwrap());
    let expected_target = RecoveryEndpoint::from(s.native_transfer.target.catalog.as_ref().unwrap());
    let mut rt = mount(s, (880.0, 600.0), false);
    node(&rt, "data-sync-pending-hint");
    node(&rt, "data-sync-not-executed-hint");
    assert!(!has(&rt, "data-sync-verify-recovery-queued-before-restart"));
    click(&mut rt, "data-sync-verify-recovery-restart-candidate");
    let epoch = match requests.borrow().as_slice() {
        [AdapterJob::NativeDataSync {
            epoch,
            request: Request::VerifyRecovery { job_id, state_version, source, target },
        }] => {
            assert_eq!(job_id, &receipt.id);
            assert_eq!(Some(*state_version), receipt.state_version);
            assert_eq!(source, &expected_source);
            assert_eq!(target, &expected_target);
            *epoch
        }
        other => panic!("expected only read-only recovery request, got {}", other.len()),
    };
    assert!(!node(&rt, "data-sync-verify-recovery-restart-candidate").focusable);
    let mut verified = receipt.clone();
    verified.state_version = Some(receipt.state_version.unwrap() + 1);
    verified.recovery_verdict = Some(JobRecoveryVerdict::RequireManualReview);
    verified.recovery_evidence = Some(RecoveryEvidence::ScopeReauthorized);
    rt.state.deliver_host_job(AdapterDelivery::NativeDataSync {
        epoch: epoch.wrapping_sub(1), result: Ok(Response::RecoveryVerified(verified.clone())),
    });
    assert_eq!(rt.state.native_transfer.sync_jobs[0], receipt);
    rt.state.deliver_host_job(AdapterDelivery::NativeDataSync {
        epoch, result: Ok(Response::RecoveryVerified(verified.clone())),
    });
    // Production poll_child returns dirty for host deliveries. This test
    // injects them directly into state, so reproduce the same repaint.
    rt.invalidate();
    for _ in 0..4 { rt.frame(1.0 / 60.0); }
    assert_eq!(rt.state.native_transfer.sync_jobs[0], verified);
    assert!(rt.state.native_transfer.formal_sync.comparison.is_none());
    assert!(rt.state.native_transfer.formal_sync.preview.is_none());
    assert!(rt.state.native_transfer.step == Objects);
    assert!(!has(&rt, "data-sync-verify-recovery-restart-candidate"));
    assert!(!has(&rt, "data-sync-pending-hint"));
    assert!(has_text(&rt, t("migrationJob.recoveryManualReview")));
    assert_eq!(requests.borrow().len(), 1);

    // A stale read result cannot replace the persisted newer receipt, and a
    // later successful refresh clears the existing hydration error.
    rt.state.deliver_host_job(AdapterDelivery::NativeDataSyncJobsRead(Err("hydration red".into())));
    rt.state.deliver_host_job(AdapterDelivery::NativeDataSyncJobsRead(Ok(vec![receipt])));
    rt.invalidate();
    for _ in 0..4 { rt.frame(1.0 / 60.0); }
    assert_eq!(rt.state.native_transfer.sync_jobs[0], verified);
    assert!(rt.state.native_transfer.sync_jobs_error.is_none());
    assert!(!has(&rt, "data-sync-verify-recovery-restart-candidate"));
}

#[test]
fn sync_recovery_without_selected_endpoints_never_enqueues_a_request() {
    use datazen_ui_api::{
        native_data_sync::{ApplyJobReceipt, JobRecoveryVerdict},
        AdapterDelivery, JobState,
    };
    let mut s = state(SyncPreview, Endpoints);
    let requests = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    s.desktop = Box::new(WindowAdapter { recovery_jobs: Some(requests.clone()), ..WindowAdapter::default() });
    s.native_transfer.target.install_import_catalog(None);
    s.deliver_host_job(AdapterDelivery::NativeDataSyncJobsRead(Ok(vec![ApplyJobReceipt {
        id: "missing-endpoints".into(), kind: "dataSyncApply".into(), state: JobState::Failed,
        committed: Some(0), cancel_requested: false, state_version: Some(2),
        recovery_verdict: Some(JobRecoveryVerdict::PendingVerification),
        recovery_evidence: None,
    }])));
    let mut rt = mount(s, MINIMUM, false);
    click(&mut rt, "data-sync-verify-recovery-missing-endpoints");
    assert!(requests.borrow().is_empty());
    assert_eq!(rt.state.native_transfer.formal_sync.operation_error.as_ref().unwrap().message,
        t("migrationJob.recoverySelectEndpoints"));
    assert!(!rt.state.native_transfer.formal_sync.busy());
}

#[test]
fn sync_manual_review_after_verification_unavailable_is_not_reported_as_scope_evidence() {
    use datazen_ui_api::{
        native_data_sync::{ApplyJobReceipt, JobRecoveryVerdict, RecoveryEvidence, Request, Response},
        AdapterDelivery, JobState,
    };
    let mut s = reviewed_sync(Preview);
    let requests = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    s.desktop = Box::new(WindowAdapter { recovery_jobs: Some(requests.clone()), ..WindowAdapter::default() });
    let mut receipt = ApplyJobReceipt {
        id: "verification-unavailable".into(), kind: "dataSyncApply".into(), state: JobState::Failed,
        committed: Some(0), cancel_requested: false, state_version: Some(8),
        recovery_verdict: Some(JobRecoveryVerdict::PendingVerification),
        recovery_evidence: None,
    };
    s.deliver_host_job(AdapterDelivery::NativeDataSyncJobsRead(Ok(vec![receipt.clone()])));
    let mut rt = mount(s, MINIMUM, false);
    click(&mut rt, "data-sync-verify-recovery-verification-unavailable");
    let epoch = match requests.borrow().as_slice() {
        [AdapterJob::NativeDataSync { epoch, request: Request::VerifyRecovery { .. } }] => *epoch,
        _ => panic!("missing recovery request"),
    };
    receipt.state_version = Some(9);
    receipt.recovery_verdict = Some(JobRecoveryVerdict::RequireManualReview);
    receipt.recovery_evidence = Some(RecoveryEvidence::Unavailable);
    rt.state.deliver_host_job(AdapterDelivery::NativeDataSync {
        epoch, result: Ok(Response::RecoveryVerified(receipt.clone())),
    });
    rt.invalidate();
    for _ in 0..4 { rt.frame(1.0 / 60.0); }
    assert_eq!(rt.state.native_transfer.sync_jobs[0], receipt);
    assert!(!rt.state.native_transfer.formal_sync.recovery_notice);
    assert!(rt.state.native_transfer.formal_sync.comparison.is_none());
    assert!(rt.state.native_transfer.step == Objects);
    assert!(!has_text(&rt, t("migrationJob.recoveryManualReview")));
    node(&rt, "data-sync-error-dialog");
    assert_eq!(
        rt.state.native_transfer.formal_sync.operation_error.as_ref().unwrap().message,
        "Data Sync recovery verification is unavailable. Compare current data before applying anything."
    );
    assert_eq!(requests.borrow().len(), 1);
}
