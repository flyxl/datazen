
use datazen_ui::test_support::*;

#[test]
fn the_yaml_editor_host_renders_in_the_yaml_mode() {
    let mut runtime = runtime();
    runtime.frame(0.0);
    let (x, y) = runtime.find("rail-workflows").expect("workflows navigation");
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(1.0);

    let (x, y) = runtime.find("workflow-audit-edit").expect("the edit affordance");
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(1.0);
    assert!(
        runtime.find("workflow-yaml-editor").is_none(),
        "the visual mode mounts no yaml surface"
    );
    let (x, y) = runtime.find("workflow-mode-yaml").expect("the yaml mode tab");
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(1.0);

    assert!(
        runtime.find("workflow-yaml-editor").is_some(),
        "the yaml editor host is the real surface"
    );
    assert!(
        runtime.find("yaml-editor-field").is_some(),
        "the document surface renders"
    );
}

#[test]
fn the_line_number_gutter_counts_the_document() {
    let mut runtime = runtime();
    runtime.frame(0.0);
    let (x, y) = runtime.find("rail-workflows").expect("workflows navigation");
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(1.0);
    let (x, y) = runtime.find("workflow-audit-edit").expect("the edit affordance");
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(1.0);
    let (x, y) = runtime.find("workflow-mode-yaml").expect("the yaml mode tab");
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(1.0);

    let rows = datazen_ui::sql_editor::split_lines(runtime.state.workflow_yaml().unwrap().doc()).len();
    assert!(rows >= 3, "the lite writer's document has content rows");
    assert!(
        runtime.find(&format!("yaml-line-no-{}", rows - 1)).is_some(),
        "the last row ({}) carries its number",
        rows - 1
    );
    assert!(
        runtime.find(&format!("yaml-line-no-{rows}")).is_none(),
        "no row past the document's end"
    );
    assert!(runtime.find("sql-line-2").is_some(), "the shared line renderer");
}

#[test]
fn the_lint_gutter_flags_an_unclosed_param_line_and_clears_when_fixed() {
    let mut runtime = runtime();
    runtime.frame(0.0);
    let (x, y) = runtime.find("rail-workflows").expect("workflows navigation");
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(1.0);
    let (x, y) = runtime.find("workflow-audit-edit").expect("the edit affordance");
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(1.0);
    let (x, y) = runtime.find("workflow-mode-yaml").expect("the yaml mode tab");
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(1.0);

    assert!(
        runtime.find("yaml-lint-flag-0").is_none(),
        "the loaded draft's yaml has no unclosed parameter reference"
    );

    *runtime.state.workflow_yaml_mut().unwrap() =
        datazen_ui::sql_editor::SqlEditor::from_doc("sql: SELECT ${id FROM t\n");
    runtime.settle_all();
    runtime.frame(0.0);

    assert!(
        runtime.find("yaml-lint-flag-0").is_some(),
        "the unclosed parameter reference flags its line"
    );
    assert!(
        runtime.find("yaml-lint-flag-1").is_none(),
        "a line without an opener stays clean"
    );

    *runtime.state.workflow_yaml_mut().unwrap() =
        datazen_ui::sql_editor::SqlEditor::from_doc("sql: SELECT ${id} FROM t\n");
    runtime.settle_all();
    runtime.frame(0.0);
    assert!(
        runtime.find("yaml-lint-flag-0").is_none(),
        "the closed reference clears the flag"
    );
}
