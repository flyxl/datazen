use crate::{MemoryWorkspace, WorkspaceApi};

#[test]
fn snippets_add_update_delete_and_refuse_duplicates() {
    let mut workspace = MemoryWorkspace::new();
    assert!(workspace.snippets().is_empty());
    workspace
        .save_snippet("top", "SELECT * FROM customers LIMIT 10")
        .unwrap();
    assert_eq!(workspace.snippets().len(), 1);

    assert!(
        workspace.save_snippet("top", "SELECT 1").is_err(),
        "a duplicate name is refused"
    );
    assert_eq!(
        workspace.snippets()[0].sql,
        "SELECT * FROM customers LIMIT 10",
        "the refused save changed nothing"
    );

    workspace.update_snippet("top", "SELECT 1").unwrap();
    assert_eq!(
        workspace.snippets()[0].sql,
        "SELECT 1",
        "update changes the sql"
    );
    assert!(workspace.update_snippet("missing", "SELECT 1").is_err());
    assert!(
        workspace.save_snippet("  ", "SELECT 1").is_err(),
        "a name is required"
    );

    workspace.delete_snippet("top").unwrap();
    assert!(workspace.snippets().is_empty());
    assert!(workspace.delete_snippet("top").is_err());
}

#[test]
fn a_dashboard_starts_with_no_widgets() {
    let workspace = MemoryWorkspace::new();
    assert!(
        workspace.dashboard_widgets().is_empty(),
        "the widget list starts empty"
    );
}

#[test]
fn a_bar_widget_gets_its_integers_from_the_port() {
    let mut workspace = MemoryWorkspace::new();
    assert!(
        workspace.save_dashboard_widget("", "select 1").is_err(),
        "a title is required"
    );
    let id = workspace
        .save_dashboard_widget("Weekly", "select 1")
        .unwrap();
    assert_eq!(id, 1);
    let bars = workspace.widget_bars(id).unwrap();
    assert_eq!(bars.first().map(|(label, _)| label.as_str()), Some("mon"));
    assert_eq!(bars[0].1, 0, "the zero bar is in the data");
    assert_eq!(bars.last().unwrap().1, 12, "the maximum is in the data");
    assert!(workspace.widget_bars(999).is_err());
    let second = workspace
        .save_dashboard_widget("Monthly", "select 2")
        .unwrap();
    assert_eq!(second, 2);
    assert_eq!(workspace.dashboard_widgets().len(), 2);
}

#[test]
fn workflows_read_sorted_by_name() {
    let workspace = MemoryWorkspace::new();
    let workflows = workspace.workflows();
    let names: Vec<&str> = workflows.iter().map(|flow| flow.name.as_str()).collect();
    assert_eq!(
        names,
        vec!["audit", "nightly-backup", "weekly-report"],
        "reads sort by name"
    );
    assert_eq!(workflows[0].steps, vec!["compare structures", "apply plan"]);
}

#[test]
fn saving_a_workflow_replaces_its_steps() {
    let mut workspace = MemoryWorkspace::new();
    assert!(
        workspace.save_workflow("", &[]).is_err(),
        "a name is required"
    );
    workspace
        .save_workflow(
            "audit",
            &["reordered".to_owned(), "compare structures".to_owned()],
        )
        .unwrap();
    let audit = workspace
        .workflows()
        .into_iter()
        .find(|flow| flow.name == "audit")
        .unwrap();
    assert_eq!(audit.steps, vec!["reordered", "compare structures"]);
    let count = workspace.workflows().len();
    workspace
        .save_workflow("fresh", &["one".to_owned()])
        .unwrap();
    assert_eq!(workspace.workflows().len(), count + 1, "a new name appends");
}

#[test]
fn workflow_runs_separate_failing_and_successful_steps() {
    let mut workspace = MemoryWorkspace::new();
    let results = workspace.run_workflow("audit").unwrap();
    assert_eq!(results.len(), 2);
    assert_eq!(results[0].step, "compare structures");
    assert!(results[0].ok);
    assert_eq!(results[0].summary, "ok: 12 rows");
    assert_eq!(results[1].step, "apply plan");
    assert!(!results[1].ok, "the applying step fails");
    assert_eq!(results[1].summary, "the replica refused the plan");
    assert!(workspace.run_workflow("missing").is_err());
    let backup = workspace.run_workflow("nightly-backup").unwrap();
    assert!(
        backup.iter().all(|step| step.ok),
        "nothing to apply, all steps pass"
    );
}
