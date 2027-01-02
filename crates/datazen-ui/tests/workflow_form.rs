
use std::collections::BTreeMap;

use rune::{Cx, El, Env, Runtime, TextEdit};
use serde_json::{json, Value};
use datazen_ui_api::{CommandAccessLevel, CommandCategory};

use datazen_ui::i18n::t;
use datazen_ui::views::{
    auto_fill_single_databases, command_option_label, compact_save_disabled,
    connection_allows_multi_db, db_registry_meta, default_input, effective_connection,
    multi_db_connections, seed_json_text, workflow_definitions, WorkflowCommandDefinition,
    WorkflowCommandMetadata, WorkflowConnectionOption, WorkflowDraft, WorkflowForm,
    WorkflowFormSelect, WorkflowFormVariant, WorkflowStepDraft, WorkflowStepKind,
};
use datazen_ui::AppState;


fn env() -> Env {
    Env {
        system_dark: true,
        scale: 1.0,
    }
}

fn element(rt: &Runtime<AppState>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is laid out"))
}

fn has_key(rt: &Runtime<AppState>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn click(rt: &mut Runtime<AppState>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is laid out"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

fn type_into(rt: &mut Runtime<AppState>, key: &str, text: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is laid out"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    rt.paste(text);
    rt.frame(0.0);
    rt.frame(0.0);
}

fn page_view(state: &AppState, _cx: &mut Cx<AppState>) -> El {
    WorkflowForm::new(
        &state.workflow.workflow_form_connections,
        state.workflow_form_slots(),
    )
    .build(state, true)
}

fn compact_view(state: &AppState, _cx: &mut Cx<AppState>) -> El {
    WorkflowForm::new(
        &state.workflow.workflow_form_connections,
        state.workflow_form_slots(),
    )
    .variant(WorkflowFormVariant::Compact {
        on_save: AppState::save_workflow_edit_panel,
        on_cancel: AppState::close_edit_panel,
    })
    .build(state, true)
}

fn compact_editing_view(state: &AppState, _cx: &mut Cx<AppState>) -> El {
    WorkflowForm::new(
        &state.workflow.workflow_form_connections,
        state.workflow_form_slots(),
    )
    .variant(WorkflowFormVariant::Compact {
        on_save: AppState::save_workflow_edit_panel,
        on_cancel: AppState::close_edit_panel,
    })
    .editing_id(Some(state.workflow_draft().id.text.as_str()))
    .build(state, true)
}

fn page_runtime(state: AppState) -> Runtime<AppState> {
    let mut rt = Runtime::new(state, page_view, (960.0, 1400.0), env());
    rt.frame(0.0);
    rt.frame(0.0);
    rt
}

fn compact_runtime(state: AppState) -> Runtime<AppState> {
    let mut rt = Runtime::new(state, compact_view, (480.0, 720.0), env());
    rt.frame(0.0);
    rt.frame(0.0);
    rt
}


fn pg_connection() -> WorkflowConnectionOption {
    WorkflowConnectionOption {
        id: "c1".to_owned(),
        name: "pg-main".to_owned(),
        database_type: "postgresql".to_owned(),
        database: None,
    }
}

fn sqlite_connection() -> WorkflowConnectionOption {
    WorkflowConnectionOption {
        id: "c3".to_owned(),
        name: "lite-dev".to_owned(),
        database_type: "sqlite".to_owned(),
        database: None,
    }
}

fn state_with_connections() -> AppState {
    let mut state = AppState::default();
    state.workflow.workflow_form_connections = vec![pg_connection(), sqlite_connection()];
    state
        .workflow.workflow_form_databases
        .insert("c1".to_owned(), vec!["app".to_owned()]);
    state
}

fn command_def(
    id: &str,
    name: &str,
    workflow: bool,
    deprecated: bool,
) -> WorkflowCommandDefinition {
    WorkflowCommandDefinition {
        id: id.to_owned(),
        name: name.to_owned(),
        description: Some("检查连接是否可用".to_owned()),
        input_schema: json!({}),
        output_schema: None,
        permissions: Vec::new(),
        metadata: metadata(CommandCategory::Query, None, workflow, deprecated),
    }
}

fn metadata(
    category: CommandCategory,
    risk: Option<CommandAccessLevel>,
    workflow: bool,
    deprecated: bool,
) -> WorkflowCommandMetadata {
    WorkflowCommandMetadata {
        category,
        risk,
        workflow,
        ui: true,
        deprecated,
        replaced_by: None,
        requires_connection: true,
        save_dialog: None,
    }
}

fn ping_definition() -> WorkflowCommandDefinition {
    WorkflowCommandDefinition {
        id: "ping".to_owned(),
        name: "Ping".to_owned(),
        description: Some("检查连接是否可用".to_owned()),
        input_schema: json!({
            "properties": {
                "sql": {"type": "string", "title": "SQL"},
                "retries": {"type": "integer", "title": "重试次数"},
                "enabled": {"type": "boolean"},
                "targets": {"type": "array"},
            },
            "required": ["sql"],
        }),
        output_schema: None,
        permissions: Vec::new(),
        metadata: metadata(
            CommandCategory::Observe,
            Some(CommandAccessLevel::HighRisk),
            true,
            false,
        ),
    }
}

fn command_state() -> AppState {
    let mut state = state_with_connections();
    let mut draft = WorkflowDraft::empty();
    let mut step = WorkflowStepDraft::command("step1");
    step.connection = Some("c1".to_owned());
    draft.steps = vec![step];
    *state.workflow_draft_mut() = draft;
    state.workflow.workflow_form_commands.insert(
        "c1".to_owned(),
        vec![ping_definition(), command_def("drop", "Drop", true, true)].into(),
    );
    state
}

fn chosen_command_runtime(state: AppState) -> Runtime<AppState> {
    let mut rt = page_runtime(state);
    click(&mut rt, "workflow-form-step-0-command-trigger");
    click(&mut rt, "option1");
    rt.frame(0.0);
    rt
}


#[test]
fn the_page_form_mounts_its_keyed_parts_over_the_real_state() {
    let mut rt = page_runtime(state_with_connections());

    let order = [
        "workflow-form-id-name",
        "workflow-form-description",
        "workflow-form-connection-trigger",
        "workflow-form-schedule",
        "workflow-form-variables-head",
        "workflow-form-steps-head",
    ];
    let mut previous_bottom = 0.0;
    for key in order {
        let e = element(&rt, key);
        assert!(
            e.rect[1] >= previous_bottom - 0.5,
            "{key} at {:?} sits below {previous_bottom}",
            e.rect
        );
        previous_bottom = e.rect[1] + e.rect[3];
    }

    assert_eq!(element(&rt, "workflow-form-id").role, "textbox");
    assert_eq!(element(&rt, "workflow-form-name").role, "textbox");
    assert_eq!(
        element(&rt, "workflow-form-connection-trigger").role,
        "combobox"
    );
    assert_eq!(
        element(&rt, "workflow-form-schedule-enabled").role,
        "checkbox"
    );
    assert_eq!(element(&rt, "workflow-form-add-variable").role, "button");
    assert_eq!(element(&rt, "workflow-form-add-step").role, "button");
    assert_eq!(
        element(&rt, "workflow-form-variables-label")
            .text
            .as_deref(),
        Some(t("workflows.form.variables")),
        "变量 label from the zh table"
    );
    assert_eq!(
        element(&rt, "workflow-form-steps-label").text.as_deref(),
        Some(t("workflows.steps")),
        "步骤 label from the zh table"
    );
    assert_eq!(
        element(&rt, "workflow-form-connection-hint")
            .text
            .as_deref(),
        Some(t("hub.workflowConnectionHint"))
    );

    assert!(has_key(&rt, "workflow-form-step-0"));
    assert!(has_key(&rt, "workflow-form-step-0-head"));
    assert!(has_key(&rt, "workflow-form-step-0-id"));
    assert!(has_key(&rt, "workflow-form-step-0-type-trigger"));
    assert!(has_key(&rt, "workflow-form-step-0-sql"));

    assert!(!has_key(&rt, "workflow-form-save"));
    assert!(
        !has_key(&rt, "workflow-editor-action-bar"),
        "a standalone page body cannot mount its own editor action bar"
    );
    type_into(&mut rt, "workflow-form-id", "wf1");
    type_into(&mut rt, "workflow-form-name", "夜跑");

    click(&mut rt, "workflow-form-connection-trigger");
    assert!(has_key(&rt, "option1"), "the connection listbox opened");
    click(&mut rt, "option1");
    match rt.state.workflow_draft().connection.as_deref() {
        Some("c1") => {}
        other => panic!("draft.connection is {other:?}, want Some(\"c1\")"),
    }
    assert!(
        has_key(&rt, "workflow-form-database-trigger"),
        "a multi-db connection offers the database picker"
    );
    click(&mut rt, "workflow-form-database-trigger");
    click(&mut rt, "option1");
    match rt.state.workflow_draft().database.as_deref() {
        Some("app") => {}
        other => panic!("draft.database is {other:?}, want Some(\"app\")"),
    }
    assert!(
        !has_key(&rt, "workflow-form-database-loading"),
        "the loaded list replaces the loading line"
    );

    let bare = page_runtime(AppState::default());
    assert!(has_key(&bare, "workflow-form-step-0"));
    assert!(!has_key(&bare, "workflow-form-step-0-connection-trigger"));
    assert!(!has_key(&bare, "workflow-form-step-0-database-trigger"));
}

#[test]
fn the_page_root_keeps_reacts_max_w_3xl_centered_column_geometry() {
    let rt = page_runtime(state_with_connections());
    let root = element(&rt, "workflow-form-root");
    assert!(
        (root.rect[2] - 768.0).abs() < 0.5,
        "max-w-3xl: {:?}",
        root.rect
    );
    let grid = element(&rt, "workflow-form-id-name");
    assert!(
        (grid.rect[1] - root.rect[1] - 24.0).abs() < 0.5,
        "pt-6: root {:?}, grid {:?}",
        root.rect,
        grid.rect
    );
    assert!(
        (grid.rect[0] - (root.rect[0] + 24.0)).abs() < 0.5,
        "px-6 left: {:?}",
        grid.rect
    );
    assert!(
        (grid.rect[2] - (root.rect[2] - 48.0)).abs() < 0.5,
        "px-6 width: {:?}",
        grid.rect
    );
    let id = element(&rt, "workflow-form-id");
    let name = element(&rt, "workflow-form-name");
    assert!(
        (id.rect[1] - name.rect[1]).abs() < 0.5,
        "the columns share a band: id {:?}, name {:?}",
        id.rect,
        name.rect
    );
    assert!(
        (name.rect[0] - id.rect[0] - id.rect[2] - 16.0).abs() < 0.5,
        "gap-4: id {:?}, name {:?}",
        id.rect,
        name.rect
    );
    assert!(
        (id.rect[2] - name.rect[2]).abs() < 0.5,
        "equal halves: id {:?}, name {:?}",
        id.rect,
        name.rect
    );
    let hint = element(&rt, "workflow-form-connection-hint");
    let schedule = element(&rt, "workflow-form-schedule");
    assert!(
        (schedule.rect[1] - hint.rect[1] - hint.rect[3] - 16.0).abs() < 0.5,
        "space-y-4: hint {:?}, schedule {:?}",
        hint.rect,
        schedule.rect
    );
    let checkbox = element(&rt, "workflow-form-schedule-enabled");
    assert!(
        (checkbox.rect[1] - schedule.rect[1] - 12.0).abs() < 0.5,
        "p-3 box: schedule {:?}, checkbox {:?}",
        schedule.rect,
        checkbox.rect
    );
}


#[test]
fn the_compact_variant_boxes_in_p3_and_gates_its_save() {
    let mut state = AppState::default();
    state.open_workflow_edit_panel(None);
    let mut rt = compact_runtime(state);
    let root = element(&rt, "workflow-form-root");
    assert!(
        (root.rect[2] - 480.0).abs() < 0.5,
        "w-full: {:?}",
        root.rect
    );
    let title = element(&rt, "workflow-form-compact-title");
    assert_eq!(title.text.as_deref(), Some("新建工作流"), "zh create title");
    assert!(
        (title.rect[1] - root.rect[1] - 12.0).abs() < 0.5,
        "p-3: root {:?}, title {:?}",
        root.rect,
        title.rect
    );
    let footer = element(&rt, "workflow-form-footer");
    let save = element(&rt, "workflow-form-save");
    let cancel = element(&rt, "workflow-form-cancel");
    assert_eq!(save.label.as_deref(), Some("保存"), "zh save");
    assert_eq!(cancel.label.as_deref(), Some("取消"), "zh cancel");
    assert_eq!(save.role, "button");
    assert!(
        save.rect[0] < cancel.rect[0],
        "Save precedes Cancel (React order)"
    );
    assert!(
        (cancel.rect[0] - save.rect[0] - save.rect[2] - 8.0).abs() < 0.5,
        "gap-2: save {:?}, cancel {:?}",
        save.rect,
        cancel.rect
    );
    assert!(
        (save.rect[1] - footer.rect[1] - 4.0).abs() < 0.5,
        "pt-1: footer {:?}, save {:?}",
        footer.rect,
        save.rect
    );
    assert!(
        (footer.rect[0] + footer.rect[2] - cancel.rect[0] - cancel.rect[2]).abs() < 0.5,
        "justify-end: footer {:?}, cancel {:?}",
        footer.rect,
        cancel.rect
    );
    assert!(
        (save.rect[3] - 20.0).abs() < 0.5,
        "the px-3 py-1 small button is 20pt: {:?}",
        save.rect
    );
    assert!(!save.focusable, "an empty draft disables the compact Save");
    assert!(cancel.focusable, "Cancel stays enabled beside it");

    rt.settle_all();
    rt.frame(0.0);
    click(&mut rt, "workflow-form-save");
    assert!(
        rt.state.workflow.workflow_feedback.is_empty(),
        "a disabled Save press does nothing"
    );

    type_into(&mut rt, "workflow-form-id", "wf1");
    type_into(&mut rt, "workflow-form-name", "夜跑");
    assert!(
        element(&rt, "workflow-form-save").focusable,
        "the gate opened"
    );
    click(&mut rt, "workflow-form-save");
    assert_eq!(
        rt.state.workflow.workflow_feedback,
        datazen_ui::i18n::t("workflows.saved"),
        "the enabled Save called the bound editor owner"
    );
    assert!(rt.state.workflow.workflow_panels.is_empty(), "Save closes that editor");
    use datazen_ui_api::WorkspaceApi;
    let saved = rt
        .state
        .workspace
        .workflows()
        .into_iter()
        .find(|flow| flow.name == "夜跑")
        .expect("the registry saved the draft");
    assert_eq!(saved.steps, vec!["step1".to_owned()]);

    rt.state.open_workflow_edit_panel(None);
    rt.settle_all();
    rt.frame(0.0);
    click(&mut rt, "workflow-form-cancel");
    assert!(
        rt.state.workflow.workflow_panels.is_empty(),
        "Cancel called the bound editor"
    );

    let mut state = AppState::default();
    state.workflow_draft_mut().id = TextEdit::new("existing".to_owned());
    let mut editing = Runtime::new(state, compact_editing_view, (480.0, 720.0), env());
    editing.frame(0.0);
    editing.frame(0.0);
    assert_eq!(
        element(&editing, "workflow-form-compact-title")
            .text
            .as_deref(),
        Some("编辑"),
        "zh edit title"
    );
    assert!(
        !element(&editing, "workflow-form-id").focusable,
        "editingId disables the id input"
    );
}


#[test]
fn steps_add_remove_and_rekey_while_the_query_sql_frame_holds_h36() {
    let mut rt = page_runtime(state_with_connections());
    let frame = element(&rt, "workflow-form-step-0-sql");
    assert!(
        (frame.rect[3] - 144.0).abs() < 0.5,
        "h-36: {:?}",
        frame.rect
    );
    assert!(
        rt.elements().iter().any(|e| e.focusable
            && e.key.as_deref() == Some("input")
            && e.path
                .starts_with(&element(&rt, "workflow-form-step-0-sql-input").path)),
        "the query SQL is directly editable inside the preserved frame"
    );
    let card = element(&rt, "workflow-form-step-0");
    let head = element(&rt, "workflow-form-step-0-head");
    assert!(
        (head.rect[1] - card.rect[1] - 12.0).abs() < 0.5,
        "the card's p-3: card {:?}, head {:?}",
        card.rect,
        head.rect
    );
    assert!(
        (frame.rect[1] - head.rect[1] - head.rect[3] - 8.0).abs() < 0.5,
        "the card's space-y-2: head {:?}, frame {:?}",
        head.rect,
        frame.rect
    );
    assert!(rt.state.workflow_draft().steps[0].sql.text.is_empty());
    assert!(include_str!("../src/views/workflow/workflow_form/rows.rs")
        .contains(".placeholder(\"SELECT ...\")"));
    assert!(!has_key(&rt, "workflow-form-step-0-remove"));

    click(&mut rt, "workflow-form-add-step");
    assert!(has_key(&rt, "workflow-form-step-1"));
    assert!(has_key(&rt, "workflow-form-step-1-command-trigger"));
    assert!(
        !has_key(&rt, "workflow-form-step-1-sql"),
        "the added step is a command step, not a query step"
    );
    match rt.state.workflow_draft().steps.get(1) {
        Some(step) => {
            assert_eq!(step.kind, WorkflowStepKind::Command);
            assert_eq!(step.id.text, "step2", "React's step{{len+1}} naming");
        }
        None => panic!("the add button pushed a second step"),
    }
    assert!(has_key(&rt, "workflow-form-step-0-remove"));
    assert!(has_key(&rt, "workflow-form-step-1-remove"));

    type_into(&mut rt, "workflow-form-step-1-id", "X");
    match rt.state.workflow_draft().steps.get(1) {
        Some(step) => assert_eq!(step.id.text, "step2X", "the edit landed on step 1"),
        None => panic!("step 1 still exists"),
    }
    match rt.state.workflow_draft().steps.first() {
        Some(step) => assert_eq!(step.id.text, "step1", "step 0 untouched"),
        None => panic!("step 0 exists"),
    }

    click(&mut rt, "workflow-form-step-0-remove");
    assert!(!has_key(&rt, "workflow-form-step-1"));
    assert_eq!(rt.state.workflow_draft().steps.len(), 1);
    match rt.state.workflow_draft().steps.first() {
        Some(step) => {
            assert_eq!(step.id.text, "step2X", "the survivor kept its edit");
            assert_eq!(step.kind, WorkflowStepKind::Command);
        }
        None => panic!("one step remains"),
    }
    assert!(!has_key(&rt, "workflow-form-step-0-remove"));
}


#[test]
fn variable_rows_add_choose_a_type_toggle_and_remove() {
    let mut rt = page_runtime(state_with_connections());
    assert!(has_key(&rt, "workflow-form-variables-label"));
    assert!(!has_key(&rt, "workflow-form-variable-0"));

    click(&mut rt, "workflow-form-add-variable");
    assert!(has_key(&rt, "workflow-form-variable-0"));
    assert!(has_key(&rt, "workflow-form-variable-0-name"));
    assert!(has_key(&rt, "workflow-form-variable-0-type-trigger"));
    assert!(has_key(&rt, "workflow-form-variable-0-description"));
    assert!(has_key(&rt, "workflow-form-variable-0-required"));
    assert!(has_key(&rt, "workflow-form-variable-0-remove"));
    match rt.state.workflow_draft().variables.first() {
        Some(var) => {
            assert_eq!(var.var_type, "string");
            assert!(!var.required);
        }
        None => panic!("the row landed in the draft"),
    }

    click(&mut rt, "workflow-form-variable-0-type-trigger");
    assert!(has_key(&rt, "option2"), "three type options");
    click(&mut rt, "option2");
    match rt.state.workflow_draft().variables.first() {
        Some(var) => assert_eq!(var.var_type, "connection"),
        None => panic!("the row exists"),
    }

    click(&mut rt, "workflow-form-variable-0-required");
    match rt.state.workflow_draft().variables.first() {
        Some(var) => assert!(var.required, "the checkbox toggled required"),
        None => panic!("the row exists"),
    }

    click(&mut rt, "workflow-form-add-variable");
    type_into(&mut rt, "workflow-form-variable-0-name", "首");
    click(&mut rt, "workflow-form-variable-1-remove");
    assert_eq!(rt.state.workflow_draft().variables.len(), 1);
    match rt.state.workflow_draft().variables.first() {
        Some(var) => assert_eq!(var.name.text, "首", "row 0 survived row 1's removal"),
        None => panic!("one row remains"),
    }
    assert!(!has_key(&rt, "workflow-form-variable-1"));
}


#[test]
fn command_input_raw_editor_retains_invalid_text_and_only_commits_objects() {
    let raw_runtime = |schema| {
        let mut state = command_state();
        let mut definition = ping_definition();
        definition.input_schema = schema;
        state
            .workflow.workflow_form_commands
            .insert("c1".into(), vec![definition].into());
        chosen_command_runtime(state)
    };
    let mut rt = raw_runtime(json!({}));
    let key = "workflow-form-step-0-input-raw";
    type_into(&mut rt, key, "[17]");
    assert!(rt.state.workflow_draft().steps[0].input.is_empty());
    assert_eq!(rt.state.workflow.workflow_form_input_edits["step0.raw"].text, "[17]");

    let mut rt = raw_runtime(json!({ "properties": {} }));
    let input = json!({"nested": ["蓝", {"enabled": true}], "retries": 17});
    type_into(&mut rt, key, &serde_json::to_string(&input).unwrap());
    assert_eq!(
        &rt.state.workflow_draft().steps[0].input,
        input.as_object().unwrap()
    );
    rt.paste(" invalid tail");
    rt.frame(0.0);
    rt.frame(0.0);
    assert!(rt.state.workflow.workflow_form_input_edits["step0.raw"]
        .text
        .contains("invalid tail"));
    assert_eq!(
        &rt.state.workflow_draft().steps[0].input,
        input.as_object().unwrap()
    );
}

#[test]
fn the_command_step_builds_default_input_and_its_schema_editor() {
    let mut rt = page_runtime(command_state());
    click(&mut rt, "workflow-form-step-0-command-trigger");
    assert!(has_key(&rt, "option0"), "the placeholder row");
    assert!(has_key(&rt, "option1"), "Ping is offered");
    assert!(!has_key(&rt, "option2"), "deprecated Drop is filtered out");
    click(&mut rt, "option1");
    {
        let step = match rt.state.workflow_draft().steps.first() {
            Some(step) => step,
            None => panic!("the command step exists"),
        };
        assert_eq!(step.command.as_deref(), Some("ping"));
        assert_eq!(
            step.input.get("sql"),
            Some(&Value::String(String::new())),
            "string fields default to ''"
        );
        assert_eq!(
            step.input.get("retries"),
            Some(&Value::String(String::new())),
            "numbers default to '' until typed"
        );
        assert_eq!(step.input.get("enabled"), Some(&Value::Bool(false)));
        assert_eq!(step.input.get("targets"), Some(&Value::Array(Vec::new())));
    }

    let sql_frame = element(&rt, "workflow-form-step-0-input-sql-editor");
    assert!(
        (sql_frame.rect[3] - (6.0 * 17.5 + 16.0)).abs() < 0.5,
        "the command SQL field fits six Rune rows plus padding: {:?}",
        sql_frame.rect
    );
    assert_eq!(
        element(&rt, "workflow-form-step-0-input-retries").role,
        "textbox"
    );
    assert_eq!(
        element(&rt, "workflow-form-step-0-input-enabled").role,
        "checkbox"
    );
    assert!(has_key(&rt, "workflow-form-step-0-input-targets"));
    assert_eq!(
        element(&rt, "workflow-form-step-0-command-description")
            .text
            .as_deref(),
        Some("检查连接是否可用 · highRisk"),
        "description · risk, as React renders it"
    );

    type_into(&mut rt, "workflow-form-step-0-input-retries", "5");
    {
        let step = match rt.state.workflow_draft().steps.first() {
            Some(step) => step,
            None => panic!("the command step exists"),
        };
        assert_eq!(
            step.input.get("retries").and_then(Value::as_f64),
            Some(5.0),
            "Number(value) when numeric"
        );
    }
    type_into(&mut rt, "workflow-form-step-0-input-retries", "x");
    {
        let step = match rt.state.workflow_draft().steps.first() {
            Some(step) => step,
            None => panic!("the command step exists"),
        };
        assert_eq!(
            step.input.get("retries"),
            Some(&Value::String("5x".to_owned())),
            "a failed Number() keeps the raw string"
        );
    }

    let mut good = chosen_command_runtime(command_state());
    type_into(&mut good, "workflow-form-step-0-input-targets", "[\"a\"]");
    {
        let step = match good.state.workflow_draft().steps.first() {
            Some(step) => step,
            None => panic!("the command step exists"),
        };
        assert_eq!(
            step.input.get("targets"),
            Some(&json!(["a"])),
            "a parseable array replaces the default"
        );
    }
    let mut bad = chosen_command_runtime(command_state());
    type_into(&mut bad, "workflow-form-step-0-input-targets", "not json");
    {
        let step = match bad.state.workflow_draft().steps.first() {
            Some(step) => step,
            None => panic!("the command step exists"),
        };
        assert_eq!(
            step.input.get("targets"),
            Some(&Value::Array(Vec::new())),
            "a broken edit leaves the input untouched"
        );
    }
    match bad.state.workflow.workflow_form_input_edits.get("step0.targets") {
        Some(edit) => assert_eq!(edit.text, "not json", "the raw text stays visible"),
        None => panic!("the text area kept its edit"),
    }
}


#[test]
fn the_exported_rules_pin_react_semantics() {
    assert_eq!(db_registry_meta("postgresql"), Some((true, false)));
    assert_eq!(db_registry_meta("kiwi"), Some((true, true)));
    assert_eq!(db_registry_meta("sqlite"), None);

    let pg = pg_connection();
    let locked = WorkflowConnectionOption {
        database: Some("db0".to_owned()),
        ..pg.clone()
    };
    let kiwi = WorkflowConnectionOption {
        id: "kiwi".to_owned(),
        name: "kiwi".to_owned(),
        database_type: "kiwi".to_owned(),
        database: Some("domain".to_owned()),
    };
    let lite = sqlite_connection();
    assert!(!connection_allows_multi_db(None));
    assert!(connection_allows_multi_db(Some(&pg)));
    assert!(
        !connection_allows_multi_db(Some(&locked)),
        "a pinned database locks a non-domain driver"
    );
    assert!(
        connection_allows_multi_db(Some(&kiwi)),
        "domain-type drivers stay multi-db"
    );
    assert!(!connection_allows_multi_db(Some(&lite)));

    let mut draft = WorkflowDraft::empty();
    draft.connection = Some("c1".to_owned());
    let mut own = WorkflowStepDraft::command("s1");
    own.connection = Some("kiwi".to_owned());
    let mut ai = WorkflowStepDraft::query("s3");
    ai.kind = WorkflowStepKind::Ai;
    ai.connection = Some("c3".to_owned());
    draft.steps = vec![own, WorkflowStepDraft::query("s2"), ai];
    assert_eq!(
        multi_db_connections(&draft, &[pg, kiwi, lite]),
        vec!["c1".to_owned(), "kiwi".to_owned()]
    );

    let mut databases = BTreeMap::new();
    databases.insert("c1".to_owned(), vec!["app".to_owned()]);
    databases.insert("kiwi".to_owned(), vec!["a".to_owned(), "b".to_owned()]);
    let mut fill = WorkflowDraft::empty();
    fill.connection = Some("c1".to_owned());
    let mut on_kiwi = WorkflowStepDraft::query("on-kiwi");
    on_kiwi.connection = Some("kiwi".to_owned());
    fill.steps = vec![WorkflowStepDraft::query("inherits"), on_kiwi];
    assert!(auto_fill_single_databases(&mut fill, &databases));
    assert_eq!(fill.database.as_deref(), Some("app"));
    assert_eq!(fill.steps[0].database.as_deref(), Some("app"));
    assert_eq!(
        fill.steps[1].database, None,
        "two databases offer a picker, no fill"
    );
    assert!(
        !auto_fill_single_databases(&mut fill, &databases),
        "the fill is idempotent"
    );

    let mut gate = WorkflowDraft::empty();
    assert!(compact_save_disabled(&gate));
    gate.id = TextEdit::new("wf".to_owned());
    assert!(compact_save_disabled(&gate), "the name is still empty");
    gate.name = TextEdit::new("n".to_owned());
    assert!(!compact_save_disabled(&gate));
    gate.steps.clear();
    assert!(compact_save_disabled(&gate), "no steps disables Save");

    gate.steps = vec![WorkflowStepDraft::query("step1")];
    gate.schedule_interval = TextEdit::new("90".to_owned());
    assert_eq!(gate.interval_secs(), 90);
    gate.schedule_interval = TextEdit::new("abc".to_owned());
    assert_eq!(gate.interval_secs(), 3600, "NaN falls back to 3600");
    gate.schedule_interval = TextEdit::new("  42 ".to_owned());
    assert_eq!(gate.interval_secs(), 42, "trim then parse");

    let mut effective = WorkflowDraft::empty();
    effective.connection = Some("wf".to_owned());
    assert_eq!(effective_connection(&effective, &effective.steps[0]), "wf");
    effective.steps[0].connection = Some("own".to_owned());
    assert_eq!(effective_connection(&effective, &effective.steps[0]), "own");

    let backup = WorkflowCommandDefinition {
        id: "backup".to_owned(),
        name: "Backup".to_owned(),
        description: None,
        input_schema: json!({}),
        output_schema: None,
        permissions: Vec::new(),
        metadata: metadata(CommandCategory::Admin, None, true, true),
    };
    assert_eq!(command_option_label(&backup), "Backup · admin (deprecated)");
    let defs = vec![
        ping_definition(),
        command_def("internal", "Internal", false, false),
        backup,
    ];
    assert_eq!(
        workflow_definitions(&defs, None).count(),
        1,
        "workflow !== false, and not deprecated"
    );
    assert_eq!(
        workflow_definitions(&defs, Some("backup")).count(),
        2,
        "a deprecated command stays while it is the chosen one"
    );

    let defaults = default_input(Some(&ping_definition()));
    assert_eq!(defaults.get("sql"), Some(&Value::String(String::new())));
    assert_eq!(defaults.get("retries"), Some(&Value::String(String::new())));
    assert_eq!(defaults.get("enabled"), Some(&Value::Bool(false)));
    assert_eq!(defaults.get("targets"), Some(&Value::Array(Vec::new())));
    assert!(default_input(None).is_empty());

    assert_eq!(
        seed_json_text(Some(&Value::String("raw".to_owned()))),
        "raw"
    );
    assert_eq!(seed_json_text(Some(&json!({"a": 1}))), "{\n  \"a\": 1\n}");
    assert_eq!(seed_json_text(None), "");
}


#[test]
fn the_schedule_box_toggles_revealing_the_interval_and_hint() {
    let mut rt = page_runtime(state_with_connections());
    let checkbox = element(&rt, "workflow-form-schedule-enabled");
    assert_eq!(checkbox.role, "checkbox");
    assert_eq!(
        checkbox.label.as_deref(),
        Some("定时运行"),
        "the zh-CN schedule label"
    );
    assert!(!has_key(&rt, "workflow-form-schedule-interval"));
    assert!(!has_key(&rt, "workflow-form-schedule-hint"));

    click(&mut rt, "workflow-form-schedule-enabled");
    assert!(rt.state.workflow_draft().schedule_enabled);
    assert_eq!(
        element(&rt, "workflow-form-schedule-interval").role,
        "textbox",
        "the interval input appeared"
    );
    let hint = element(&rt, "workflow-form-schedule-hint");
    assert_eq!(
        hint.text.as_deref(),
        Some(t("workflows.schedule.hint")),
        "the hint reads the zh table"
    );
    assert_eq!(
        hint.text.as_deref(),
        Some("最短 30 秒。定时备份请使用含 backup/command 的工作流。"),
        "the zh-CN hint literal"
    );
    assert_eq!(
        rt.state.workflow_draft().schedule_interval.text, "3600",
        "emptyDraft seeds the interval field at 3600"
    );

    click(&mut rt, "workflow-form-schedule-enabled");
    assert!(!rt.state.workflow_draft().schedule_enabled);
    assert!(!has_key(&rt, "workflow-form-schedule-interval"));
    assert!(!has_key(&rt, "workflow-form-schedule-hint"));
}


#[test]
fn reset_workflow_form_caches_clears_ephemeral_state_but_keeps_the_draft() {
    let mut state = AppState::default();
    state.workflow.workflow_form_open = Some(WorkflowFormSelect::Connection);
    state
        .workflow.workflow_form_input_edits
        .insert("step0.sql".to_owned(), TextEdit::new("x".to_owned()));
    state.workflow_draft_mut().name = TextEdit::new("kept".to_owned());
    state.reset_workflow_form_caches();
    assert_eq!(
        state.workflow.workflow_form_open, None,
        "the one open listbox closes (React unmounts)"
    );
    assert!(
        state.workflow.workflow_form_input_edits.is_empty(),
        "the command-input text areas reset"
    );
    assert_eq!(
        state.workflow_draft().name.text, "kept",
        "the draft itself survives the reset"
    );
}
