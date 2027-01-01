//! Actual Data Sync ApplyResult verdicts, evidence, colors and actions.

use rune::{col, Cx, El, Env, Runtime};

use datazen_ui::views::data_sync::data_sync_result_step::{
    DataSyncExecutionOutcome, DataSyncExecutionResult, DataSyncResultStep,
};
use datazen_ui::views::data_sync::mapping_view::CompareSummaryStats;

fn env(dark: bool) -> Env {
    Env {
        system_dark: dark,
        scale: 1.0,
    }
}

fn stats() -> CompareSummaryStats {
    CompareSummaryStats {
        inserts: 1,
        updates: 2,
        deletes: 3,
        unchanged_tables: 4,
        incompatible: 0,
    }
}

fn execution(outcome: DataSyncExecutionOutcome, cancelled: bool) -> DataSyncExecutionResult {
    DataSyncExecutionResult {
        outcome,
        message: cancelled.then(|| "Data Sync Apply cancelled.".into()),
        inserted: if outcome == DataSyncExecutionOutcome::Committed { 9 } else { 0 },
        updated: 0,
        deleted: 0,
        job: cancelled.then(|| datazen_ui_api::native_data_sync::ApplyJobReceipt {
            id: "test-job".into(),
            kind: "apply".into(),
            state: datazen_ui_api::JobState::Cancelled,
            committed: Some(0),
            cancel_requested: true,
            state_version: None,
            recovery_verdict: None,
            recovery_evidence: None,
        }),
        remaining: None,
    }
}

#[derive(Default)]
struct Host {
    execution: Option<DataSyncExecutionResult>,
    re_compares: usize,
    copies: usize,
    explains: usize,
}

fn view(host: &Host, _cx: &mut Cx<Host>) -> El {
    // The host's own execution result rides beside the counters.
    col().w_full().h_full().child(
        DataSyncResultStep::<Host>::new(
            host.execution.as_ref(),
            stats(),
        )
        .explain_loading(false)
        .on_re_compare(|s: &mut Host| s.re_compares += 1)
        .on_copy_report(|s: &mut Host| s.copies += 1)
        .on_explain_diff(|s: &mut Host| s.explains += 1)
        .build(true),
    )
}

fn mount(host: Host) -> Runtime<Host> {
    let mut rt = Runtime::new(host, view, (960.0, 640.0), env(true));
    rt.frame(0.0);
    rt
}

fn text_of(rt: &Runtime<Host>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .and_then(|e| e.text)
        .unwrap_or_default()
}

fn has_key(rt: &Runtime<Host>, key: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn color_of(rt: &Runtime<Host>, key: &str) -> Option<rune::Color> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .and_then(|e| e.text_color)
}

fn click(rt: &mut Runtime<Host>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is laid out"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

#[test]
fn absent_or_not_started_receipt_never_claims_success() {
    for host in [
        Host::default(),
        Host {
            execution: Some(execution(DataSyncExecutionOutcome::NotStarted, false)),
            ..Host::default()
        },
    ] {
        let rt = mount(host);
        let key = "migration.verdict.notExecuted";
        assert_ne!(datazen_ui::i18n::t(key), key);
        assert_eq!(
            text_of(&rt, "data-sync-execute-done-verdict"),
            datazen_ui::i18n::t(key).to_owned()
        );
    }
}

#[test]
fn the_verdict_branches_read_their_pack_words() {
    for (outcome, word_key) in [
        (DataSyncExecutionOutcome::Unknown, "sync.executionUnknown"),
        (DataSyncExecutionOutcome::PartiallyApplied, "migration.verdict.partial"),
        (DataSyncExecutionOutcome::Committed, "sync.executeDone"),
        (DataSyncExecutionOutcome::RolledBack, "sync.rolledBack"),
    ] {
        let rt = mount(Host {
            execution: Some(execution(outcome, false)),
            ..Host::default()
        });
        assert_eq!(
            text_of(&rt, "data-sync-execute-done-verdict"),
            datazen_ui::i18n::t(word_key).to_owned(),
            "{outcome:?}"
        );
    }
}

#[test]
fn a_cancelled_rollback_reads_the_real_job_receipt() {
    let rt = mount(Host {
        execution: Some(execution(DataSyncExecutionOutcome::RolledBack, true)),
        ..Host::default()
    });
    assert_eq!(
        text_of(&rt, "data-sync-execute-done-verdict"),
        "Data Sync apply job was cancelled."
    );
}

#[test]
fn only_a_confirmed_commit_uses_the_success_color() {
    let committed = mount(Host {
        execution: Some(execution(DataSyncExecutionOutcome::Committed, false)),
        ..Host::default()
    });
    let green = color_of(&committed, "data-sync-execute-done-verdict").expect("verdict color");
    for outcome in [
        None,
        Some(DataSyncExecutionOutcome::NotStarted),
        Some(DataSyncExecutionOutcome::Unknown),
        Some(DataSyncExecutionOutcome::PartiallyApplied),
        Some(DataSyncExecutionOutcome::RolledBack),
    ] {
        let rt = mount(Host {
            execution: outcome.map(|outcome| execution(outcome, false)),
            ..Host::default()
        });
        let color = color_of(&rt, "data-sync-execute-done-verdict").expect("verdict color");
        assert_ne!(color, green, "{outcome:?} has no successful authority");
    }
}

#[test]
fn native_receipt_without_a_skip_count_never_invents_one() {
    let rt = mount(Host {
        execution: Some(execution(DataSyncExecutionOutcome::Committed, false)),
        ..Host::default()
    });
    assert!(!has_key(&rt, "data-sync-execute-done-skipped"));
}

#[test]
fn the_re_compare_button_fires_and_the_summary_is_embedded() {
    let mut rt = mount(Host {
        execution: Some(execution(DataSyncExecutionOutcome::Committed, false)),
        ..Host::default()
    });
    // The compare summary strip is embedded with its own counters.
    assert!(has_key(&rt, "data-sync-summary"));
    assert_eq!(text_of(&rt, "data-sync-summary-inserts"), "+1 插入");
    click(&mut rt, "data-sync-re-compare");
    assert_eq!(rt.state.re_compares, 1);
    // The summary's own buttons work through the step's wiring.
    click(&mut rt, "data-sync-copy-report");
    assert_eq!(rt.state.copies, 1);
    click(&mut rt, "data-sync-explain-diff");
    assert_eq!(rt.state.explains, 1);
}
