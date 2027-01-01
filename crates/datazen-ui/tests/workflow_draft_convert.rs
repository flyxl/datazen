//! Real Workflow panel variants, execution results and clock labels.

use datazen_ui::i18n::t;
use datazen_ui::views::workflow_page::{
    panel_tab_label, WorkflowHistoryPanel, WorkflowPanel, WorkflowRunPanel,
};
use datazen_ui::views::WorkflowExecutionResult;

fn result() -> WorkflowExecutionResult {
    WorkflowExecutionResult {
        success: true,
        final_output: "done".to_owned(),
        steps: Vec::new(),
        total_time_ms: 3,
        error: None,
    }
}

// ---- The guards (React 36-58) ---------------------------------------------------

#[test]
fn the_panel_variants_own_the_execution_result() {
    let run = WorkflowPanel::Run(WorkflowRunPanel::new(
        "wf-1".to_owned(),
        "etl".to_owned(),
        "nightly-etl".to_owned(),
        "2026-01-02T10:30:00Z".to_owned(),
        Some(result().into()),
        Vec::new(),
    ));
    let run_pending = WorkflowPanel::Run(WorkflowRunPanel::new(
        "wf-2".to_owned(),
        "etl".to_owned(),
        "nightly-etl".to_owned(),
        "2026-01-02T10:31:00Z".to_owned(),
        None,
        Vec::new(),
    ));
    let mut state = datazen_ui::AppState::default();
    state.open_workflow_edit_panel(Some("etl"));
    let edit = &state.workflow_panels[0];
    let history = WorkflowPanel::History(WorkflowHistoryPanel {
        id: "hist-1".to_owned(),
        history_id: "h-9".to_owned(),
        workflow_name: "nightly-etl".to_owned(),
        created_at: "2026-01-02T09:15:00Z".to_owned(),
        result: result().into(),
    });
    let ai_create = WorkflowPanel::AiCreate {
        id: "ai-1".to_owned(),
    };

    // The four real variants, one true arm each.
    assert!(matches!(&run, WorkflowPanel::Run(_)) && !matches!(edit, WorkflowPanel::Run(_)));
    assert!(
        matches!(&history, WorkflowPanel::History(_)) && !matches!(&run, WorkflowPanel::History(_))
    );
    assert!(matches!(edit, WorkflowPanel::Edit(_)) && !matches!(&history, WorkflowPanel::Edit(_)));
    assert!(
        matches!(&ai_create, WorkflowPanel::AiCreate { .. })
            && !matches!(edit, WorkflowPanel::AiCreate { .. })
    );

    // panelExecutionResult: the run's answer (null while in flight), the
    // history record; edit and ai-create carry none.
    assert!(run.execution_result().is_some());
    assert!(run_pending.execution_result().is_none());
    let read = history.execution_result().unwrap();
    assert_eq!(read.final_output, "done");
    assert!(edit.execution_result().is_none());
    assert!(ai_create.execution_result().is_none());
}

// ---- panelTabLabel (React 60-75) ---------------------------------------------------

#[test]
fn the_tab_label_reads_the_current_locale_draft_name_and_clocks() {
    // The ai-create arm.
    let ai = WorkflowPanel::AiCreate {
        id: "ai-1".to_owned(),
    };
    assert_eq!(panel_tab_label(&ai), t("workflows.aiCreate.title"));

    // The edit arms: the editing tab reads the draft's name, the empty name
    // falls back to the edit label, the create tab is the create label.
    let mut state = datazen_ui::AppState::default();
    state.open_workflow_edit_panel(Some("etl"));
    state.workflow_draft_mut().name = rune::TextEdit::new("nightly");
    assert_eq!(panel_tab_label(&state.workflow_panels[0]), "nightly");
    state.workflow_draft_mut().name = rune::TextEdit::new("");
    assert_eq!(
        panel_tab_label(&state.workflow_panels[0]),
        t("workflows.edit")
    );
    state.open_workflow_edit_panel(None);
    state.workflow_draft_mut().name = rune::TextEdit::new("nightly");
    assert_eq!(
        panel_tab_label(&state.workflow_panels[1]),
        t("workflows.create")
    );

    // The run/history arms: the name and the clock read.
    let run = WorkflowPanel::Run(WorkflowRunPanel::new(
        "wf-1".to_owned(),
        "etl".to_owned(),
        "nightly-etl".to_owned(),
        "2026-01-02T10:30:00Z".to_owned(),
        None,
        Vec::new(),
    ));
    let label = panel_tab_label(&run);
    assert!(label.starts_with("nightly-etl "), "{label}");
    let clock = label.trim_start_matches("nightly-etl ");
    assert!(
        clock.len() == 5
            && clock.as_bytes()[2] == b':'
            && clock[..2].bytes().all(|b| b.is_ascii_digit())
            && clock[3..].bytes().all(|b| b.is_ascii_digit()),
        "the 2-digit:2-digit clock shape, got {clock:?}"
    );

    // An unparseable clock input stays verbatim.
    let run_odd = WorkflowPanel::Run(WorkflowRunPanel::new(
        "wf-2".to_owned(),
        "etl".to_owned(),
        "nightly-etl".to_owned(),
        "not-a-clock".to_owned(),
        None,
        Vec::new(),
    ));
    assert_eq!(panel_tab_label(&run_odd), "nightly-etl not-a-clock");

    // The history arm reads its own clock field.
    let history = WorkflowPanel::History(WorkflowHistoryPanel {
        id: "hist-1".to_owned(),
        history_id: "h-9".to_owned(),
        workflow_name: "nightly-etl".to_owned(),
        created_at: "not-a-clock-either".to_owned(),
        result: result().into(),
    });
    assert_eq!(panel_tab_label(&history), "nightly-etl not-a-clock-either");
}
