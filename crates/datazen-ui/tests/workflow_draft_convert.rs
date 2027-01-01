//! Workflow panel guards, execution results and clock labels.

use datazen_ui::views::workflow_page::{
    WorkflowEditPanel, WorkflowHistoryPanel, WorkflowPanel, WorkflowRunPanel,
};
use datazen_ui::views::workflow_panel_guards::{
    is_ai_create_panel, is_edit_panel, is_history_detail_panel, is_workflow_run_panel,
    panel_execution_result, panel_tab_label, tab_clock, PanelTabLabels,
};
use datazen_ui::views::WorkflowExecutionResult;

fn labels() -> PanelTabLabels {
    PanelTabLabels {
        ai_create: "AI Create".to_owned(),
        edit: "Edit".to_owned(),
        create: "Create".to_owned(),
    }
}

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
fn the_panel_guards_narrow_the_union_and_the_result_read() {
    let run = WorkflowPanel::Run(WorkflowRunPanel {
        id: "wf-1".to_owned(),
        workflow_id: "etl".to_owned(),
        workflow_name: "nightly-etl".to_owned(),
        started_at: "2026-01-02T10:30:00Z".to_owned(),
        result: Some(result().into()),
        is_executing: false,
        variables: Vec::new(),
    });
    let run_pending = WorkflowPanel::Run(WorkflowRunPanel {
        id: "wf-2".to_owned(),
        workflow_id: "etl".to_owned(),
        workflow_name: "nightly-etl".to_owned(),
        started_at: "2026-01-02T10:31:00Z".to_owned(),
        result: None,
        is_executing: true,
        variables: Vec::new(),
    });
    let edit = WorkflowPanel::Edit(WorkflowEditPanel {
        id: "edit-1".to_owned(),
        editing_id: Some("etl".to_owned()),
        native_create: false,
        native_edit: None,
    });
    let history = WorkflowPanel::History(WorkflowHistoryPanel {
        id: "hist-1".to_owned(),
        history_id: "h-9".to_owned(),
        workflow_name: "nightly-etl".to_owned(),
        created_at: "2026-01-02T09:15:00Z".to_owned(),
        result: result(),
    });
    let ai_create = WorkflowPanel::AiCreate {
        id: "ai-1".to_owned(),
    };

    // The four guards, one true arm each.
    assert!(is_workflow_run_panel(&run) && !is_workflow_run_panel(&edit));
    assert!(is_history_detail_panel(&history) && !is_history_detail_panel(&run));
    assert!(is_edit_panel(&edit) && !is_edit_panel(&history));
    assert!(is_ai_create_panel(&ai_create) && !is_ai_create_panel(&edit));

    // panelExecutionResult: the run's answer (null while in flight), the
    // history record; edit and ai-create carry none.
    assert!(panel_execution_result(&run).is_some());
    assert!(panel_execution_result(&run_pending).is_none());
    let read = panel_execution_result(&history).unwrap();
    assert_eq!(read.final_output, "done");
    assert!(panel_execution_result(&edit).is_none());
    assert!(panel_execution_result(&ai_create).is_none());
}

// ---- panelTabLabel (React 60-75) ---------------------------------------------------

#[test]
fn the_tab_label_reads_the_labels_bag_the_draft_name_and_the_clocks() {
    let labels = labels();

    // The ai-create arm.
    let ai = WorkflowPanel::AiCreate {
        id: "ai-1".to_owned(),
    };
    assert_eq!(panel_tab_label(&ai, &labels, ""), "AI Create");

    // The edit arms: the editing tab reads the draft's name, the empty name
    // falls back to the edit label, the create tab is the create label.
    let editing = WorkflowPanel::Edit(WorkflowEditPanel {
        id: "edit-1".to_owned(),
        editing_id: Some("etl".to_owned()),
        native_create: false,
        native_edit: None,
    });
    assert_eq!(panel_tab_label(&editing, &labels, "nightly"), "nightly");
    assert_eq!(panel_tab_label(&editing, &labels, ""), "Edit");
    let creating = WorkflowPanel::Edit(WorkflowEditPanel {
        id: "edit-2".to_owned(),
        editing_id: None,
        native_create: false,
        native_edit: None,
    });
    assert_eq!(panel_tab_label(&creating, &labels, "nightly"), "Create");

    // The run/history arms: the name and the clock read.
    let run = WorkflowPanel::Run(WorkflowRunPanel {
        id: "wf-1".to_owned(),
        workflow_id: "etl".to_owned(),
        workflow_name: "nightly-etl".to_owned(),
        started_at: "2026-01-02T10:30:00Z".to_owned(),
        result: None,
        is_executing: true,
        variables: Vec::new(),
    });
    let label = panel_tab_label(&run, &labels, "");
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
    let run_odd = WorkflowPanel::Run(WorkflowRunPanel {
        id: "wf-2".to_owned(),
        workflow_id: "etl".to_owned(),
        workflow_name: "nightly-etl".to_owned(),
        started_at: "not-a-clock".to_owned(),
        result: None,
        is_executing: false,
        variables: Vec::new(),
    });
    assert_eq!(
        panel_tab_label(&run_odd, &labels, ""),
        "nightly-etl not-a-clock"
    );
    assert_eq!(tab_clock("not-a-clock"), "not-a-clock");

    // The history arm reads its own clock field.
    let history = WorkflowPanel::History(WorkflowHistoryPanel {
        id: "hist-1".to_owned(),
        history_id: "h-9".to_owned(),
        workflow_name: "nightly-etl".to_owned(),
        created_at: "not-a-clock-either".to_owned(),
        result: result(),
    });
    assert_eq!(
        panel_tab_label(&history, &labels, ""),
        "nightly-etl not-a-clock-either"
    );
}
