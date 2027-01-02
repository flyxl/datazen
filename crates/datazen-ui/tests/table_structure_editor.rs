//! T550: `TableStructureEditor` — mode titles, validity/capability gates,
//! toolbar states/actions, unsupported/loading/error states, plan preview and
//! rect geometry at both sizes in both palettes. No fake IPC.

use std::cell::RefCell;
use std::rc::Rc;

use rune::{col, Cx, El, Env, Runtime, TextEdit};

use datazen_ui::i18n::t;
use datazen_ui::structure_editor::{
    StructureCapabilities, StructureChangePlan, StructureColumnDraft, StructureEditorUiConfig,
};
use datazen_ui::views::table_structure_editor::{
    build, EditorMode, StructureEditorAction, StructureEditorActionFn, StructureEditorVm,
    ADD_COLUMN_KEY, ADD_INDEX_KEY, BACK_KEY, COLUMN_TABLE_KEY, ERROR_KEY, EXECUTE_KEY, EXPORT_KEY,
    LOADING_KEY, PLAN_CLOSE_KEY, PLAN_KEY, ROOT_KEY, TARGET_KEY, TITLE_KEY, UNSUPPORTED_KEY,
};

const MIN: (f32, f32) = (960.0, 640.0);
const DESIGN: (f32, f32) = (1440.0, 816.0);

#[derive(Clone)]
struct Probe {
    vm: StructureEditorVm,
    actions: Rc<RefCell<Vec<StructureEditorAction>>>,
    dark: bool,
}

fn column(name: &str) -> StructureColumnDraft {
    StructureColumnDraft {
        id: name.to_owned(),
        name: name.to_owned(),
        data_type: "int".to_owned(),
        nullable: true,
        default_value: None,
        comment: None,
        is_primary_key: false,
        is_auto_increment: false,
        is_unique: false,
    }
}

fn caps(all: bool) -> StructureCapabilities {
    StructureCapabilities {
        create_table: all,
        add_column: all,
        create_index: all,
        reorder_column: all,
        ..Default::default()
    }
}

fn vm(mode: EditorMode) -> StructureEditorVm {
    StructureEditorVm {
        mode,
        table_name: "users".to_owned(),
        initial_table_name: Some("users".to_owned()),
        database: Some("app".to_owned()),
        ui_config: Some(StructureEditorUiConfig {
            enabled: Some(true),
            default_column_type: "int".to_owned(),
        }),
        caps: Some(caps(true)),
        export_supported: true,
        columns: vec![column("id")],
        table_name_edit: TextEdit::new("users".to_owned()),
        ..Default::default()
    }
}

fn scene(vm: StructureEditorVm, dark: bool) -> Probe {
    Probe {
        vm,
        actions: Rc::new(RefCell::new(Vec::new())),
        dark,
    }
}

fn view(p: &Probe, _cx: &mut Cx<Probe>) -> El {
    let actions = p.actions.clone();
    let on_action: Option<StructureEditorActionFn<Probe>> =
        Some(Rc::new(move |_s, action| actions.borrow_mut().push(action)));
    let mut layer = Vec::new();
    build(
        &p.vm,
        &on_action,
        Some(Rc::new(|p: &mut Probe| &mut p.vm)),
        p.dark,
        &mut layer,
    );
    col().w_full().h_full().children(layer)
}

fn runtime(p: Probe, size: (f32, f32)) -> Runtime<Probe> {
    let dark = p.dark;
    let mut rt = Runtime::new(
        p,
        view,
        size,
        Env {
            system_dark: dark,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    rt
}

fn element(rt: &Runtime<Probe>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("{key} is laid out"))
}

fn has_key(rt: &Runtime<Probe>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn text(rt: &Runtime<Probe>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .and_then(|e| e.text)
        .unwrap_or_default()
}

fn click(rt: &mut Runtime<Probe>, key: &str) {
    rt.frame(0.0);
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is laid out"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

#[test]
fn titles_and_capability_validity_gates() {
    let create = vm(EditorMode::Create);
    assert_eq!(create.title(), t("common.newTable"));
    assert_eq!(create.execute_label(), t("structEditor.createTable"));
    assert!(create.is_valid());
    assert!(
        create.can_add_column(),
        "create mode uses createTable capability"
    );
    assert!(create.can_add_index());
    assert!(!create.can_export(), "create mode has no export control");

    let alter = vm(EditorMode::Alter);
    assert_eq!(
        alter.title(),
        format!("{} · users", t("common.editTableStructure"))
    );
    assert_eq!(alter.execute_label(), t("structEditor.saveChanges"));
    assert!(alter.can_export());

    let mut gated = vm(EditorMode::Create);
    gated.caps = Some(caps(false));
    assert!(!gated.can_add_column());
    assert!(!gated.can_add_index());
    let mut blank = vm(EditorMode::Create);
    blank.table_name.clear();
    assert!(!blank.is_valid());
    assert!(!blank.can_execute());
    assert!(!blank.can_preview());

    let mut executing = vm(EditorMode::Create);
    executing.executing = true;
    assert_eq!(executing.execute_label(), t("structEditor.executing"));
    assert!(!executing.can_execute());
}

#[test]
fn shell_keys_slots_and_toolbar_actions() {
    let mut state = vm(EditorMode::Alter);
    state.show_back_button = true;
    let mut rt = runtime(scene(state, true), DESIGN);
    for key in [
        ROOT_KEY,
        TITLE_KEY,
        BACK_KEY,
        COLUMN_TABLE_KEY,
        ADD_COLUMN_KEY,
        ADD_INDEX_KEY,
        EXECUTE_KEY,
    ] {
        assert!(has_key(&rt, key), "{key} is composed");
    }
    assert_eq!(
        text(&rt, TITLE_KEY),
        format!("{} · users", t("common.editTableStructure"))
    );
    assert!(has_key(&rt, TARGET_KEY));
    click(&mut rt, BACK_KEY);
    assert_eq!(
        *rt.state.actions.borrow(),
        vec![StructureEditorAction::Back]
    );

    click(&mut rt, ADD_COLUMN_KEY);
    click(&mut rt, ADD_INDEX_KEY);
    click(&mut rt, EXECUTE_KEY);
    let actions = rt.state.actions.borrow().clone();
    assert!(actions.contains(&StructureEditorAction::AddColumn));
    assert!(actions.contains(&StructureEditorAction::AddIndex));
    assert!(actions.contains(&StructureEditorAction::Execute));
}

#[test]
fn create_name_edits_feed_preview_and_driver_capability_gates_actions() {
    let mut state = vm(EditorMode::Create);
    state.table_name.clear();
    state.table_name_edit = TextEdit::new(String::new());
    let mut rt = runtime(scene(state, false), DESIGN);
    let (x, y) = rt
        .find("struct-editor-table-name")
        .expect("table name field");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.paste("customer_notes");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.vm.table_name, "customer_notes");
    click(&mut rt, "struct-editor-preview");
    assert_eq!(
        *rt.state.actions.borrow(),
        vec![
            StructureEditorAction::SetTableName("customer_notes".into()),
            StructureEditorAction::Preview,
        ]
    );

    rt.update(|state, _| state.vm.caps = Some(caps(false)));
    rt.frame(1.0 / 60.0);
    assert!(!element(&rt, "struct-editor-preview").focusable);
    assert!(!element(&rt, EXECUTE_KEY).focusable);
    click(&mut rt, "struct-editor-preview");
    click(&mut rt, EXECUTE_KEY);
    assert_eq!(rt.state.actions.borrow().len(), 2);
}

#[test]
fn create_column_edits_and_constraints_feed_the_editor_draft() {
    let mut state = vm(EditorMode::Create);
    state.columns = vec![column("")];
    state.columns[0].id = "draft-column".into();
    state.caps.as_mut().unwrap().alter_primary_key = true;
    let mut rt = runtime(scene(state, false), DESIGN);
    click(&mut rt, "structure-column-name-draft-column");
    rt.paste("customer_id");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.vm.columns[0].name, "customer_id");
    assert!(rt.state.vm.can_preview());
    click(&mut rt, "structure-column-pk-draft-column");
    click(&mut rt, "structure-column-unique-draft-column");
    let draft = &rt.state.vm.columns[0];
    assert!(draft.is_primary_key && !draft.nullable && draft.is_unique);
    click(&mut rt, "structure-column-remove-draft-column");
    assert!(rt.state.vm.columns.is_empty());
    assert!(!rt.state.vm.can_preview());
}

#[test]
fn unsupported_loading_error_and_plan_preview_states() {
    let mut unsupported = vm(EditorMode::Create);
    unsupported.ui_config = None;
    let rt = runtime(scene(unsupported, false), MIN);
    assert!(has_key(&rt, UNSUPPORTED_KEY));
    assert!(!has_key(&rt, ROOT_KEY));

    let mut loading = vm(EditorMode::Create);
    loading.loading = true;
    let rt = runtime(scene(loading, true), MIN);
    assert!(has_key(&rt, LOADING_KEY));

    let mut failed = vm(EditorMode::Create);
    failed.error = "planner exploded".to_owned();
    let rt = runtime(scene(failed, false), MIN);
    assert!(has_key(&rt, ERROR_KEY));
    assert_eq!(text(&rt, "struct-editor-error-text"), "planner exploded");

    let mut preview = vm(EditorMode::Create);
    preview.preview_plan = Some(StructureChangePlan {
        statements: Vec::new(),
        warnings: Vec::new(),
    });
    let mut rt = runtime(scene(preview, true), DESIGN);
    assert!(has_key(&rt, PLAN_KEY));
    assert!(has_key(&rt, PLAN_CLOSE_KEY));
    click(&mut rt, PLAN_CLOSE_KEY);
    assert!(rt
        .state
        .actions
        .borrow()
        .contains(&StructureEditorAction::ClosePreview));
}

#[test]
fn native_index_draft_uses_its_owner_and_local_remove_gate() {
    use datazen_ui::structure_editor::StructureIndexDraft;
    let mut state = vm(EditorMode::Create);
    state.caps = Some(StructureCapabilities {
        create_table: true, create_index: true, drop_index: false, index_type: true,
        index_methods: vec!["btree".into(), "hash".into()],
        ..Default::default()
    });
    state.columns.push(column("  email  "));
    state.indexes.push(StructureIndexDraft {
        id: "draft-1".into(), name: "idx_users".into(), columns: Vec::new(),
        is_unique: false, is_primary: false, index_type: None,
        include_columns: None, filter: None, comment: None,
    });
    state.index_name_edits.insert("draft-1".into(), TextEdit::new("idx_users"));
    let mut rt = runtime(scene(state, false), DESIGN);
    assert!(element(&rt, "structure-index-remove-draft-1").focusable,
        "removing a local draft does not require permission to drop a database index");
    click(&mut rt, "structure-index-add-draft-1-email");
    assert_eq!(rt.state.vm.indexes[0].columns, vec!["email"]);
    assert_eq!(rt.state.vm.indexes[0].name, "idx_users_email");
    assert!(!rt.state.vm.index_name_edits.contains_key("draft-1"));
    click(&mut rt, "structure-index-method-draft-1");
    assert!(has_key(&rt, "structure-index-method-draft-1-hash"));
    click(&mut rt, "structure-index-method-draft-1-hash");
    assert_eq!(rt.state.vm.indexes[0].index_type.as_deref(), Some("hash"));
    // Runtime::update publishes the external worker transition, whereas a
    // direct mutation of the fixture's public state leaves the committed tree
    // untouched until a handler invalidates it.
    rt.update(|probe, _| probe.vm.previewing = true);
    rt.frame(0.0);
    assert!(!element(&rt, "structure-index-remove-draft-1").focusable);
    assert!(has_key(&rt, "structure-index-head-3"));
    click(&mut rt, "structure-index-remove-draft-1");
    assert_eq!(rt.state.vm.indexes.len(), 1, "previewing must prevent removal");
    rt.update(|probe, _| probe.vm.previewing = false);
    rt.frame(0.0);
    assert!(element(&rt, "structure-index-remove-draft-1").focusable);
    click(&mut rt, "structure-index-remove-draft-1");
    assert!(rt.state.vm.indexes.is_empty());
}

#[test]
fn native_create_preview_keeps_driver_plan_but_paints_localized_create_label() {
    use datazen_ui::structure_editor::{PlanStatement, StatementRisk};
    let plan = StructureChangePlan {
        statements: vec![PlanStatement {
            sql: "CREATE TABLE users(id INTEGER)".into(),
            summary: "Driver-provided create description".into(),
            risk: StatementRisk::Additive,
        }],
        warnings: vec!["Driver warning".into()],
    };
    let mut state = vm(EditorMode::Create);
    state.require_preview = true;
    state.preview_plan = Some(plan.clone());
    let rt = runtime(scene(state, true), DESIGN);
    assert_eq!(text(&rt, "struct-plan-summary-0"), t("structEditor.createTable"));
    assert_eq!(text(&rt, "struct-plan-sql-0"), plan.statements[0].sql);
    assert_eq!(text(&rt, "struct-plan-risk-text-0"), "additive");
    assert_eq!(text(&rt, "struct-plan-warning-0"), "Driver warning");
    assert_eq!(rt.state.vm.preview_plan.as_ref(), Some(&plan));
}

#[test]
fn narrow_editor_scrolls_to_indexes_without_moving_the_toolbar() {
    let mut state = vm(EditorMode::Create);
    state.columns = (0..32)
        .map(|index| column(&format!("field_{index}")))
        .collect();
    let mut rt = runtime(scene(state, false), MIN);
    let [x, y, width, height] = element(&rt, "struct-editor-drafts").rect;
    let toolbar = element(&rt, "struct-editor-toolbar").rect;
    assert!(element(&rt, ADD_INDEX_KEY).rect[1] >= y + height);

    for _ in 0..8 {
        rt.wheel(x + width / 2.0, y + height / 2.0, -400.0);
        rt.frame(1.0 / 60.0);
    }
    rt.settle_all();
    let [_, index_y, _, index_height] = element(&rt, ADD_INDEX_KEY).rect;
    assert!(
        index_y >= y && index_y + index_height <= y + height,
        "index {index_y}..{} outside {y}..{}",
        index_y + index_height,
        y + height
    );
    assert_eq!(element(&rt, "struct-editor-toolbar").rect, toolbar);
    click(&mut rt, ADD_INDEX_KEY);
    assert_eq!(
        *rt.state.actions.borrow(),
        vec![StructureEditorAction::AddIndex]
    );
}

#[test]
fn geometry_both_sizes_both_palettes() {
    for (w, h) in [MIN, DESIGN] {
        for dark in [true, false] {
            let mut state = vm(EditorMode::Alter);
            state.show_back_button = true;
            state.preview_plan = Some(StructureChangePlan {
                statements: Vec::new(),
                warnings: Vec::new(),
            });
            state.error = "a fairly long failure message".to_owned();
            let rt = runtime(scene(state, dark), (w, h));
            for el in rt.elements().into_iter().filter(|e| !e.exiting) {
                let [x, y, ew, eh] = el.rect;
                assert!(
                    x >= -0.5 && x + ew <= w + 0.5,
                    "{w}x{h} dark={dark}: {:?} {:?} horizontal",
                    el.key,
                    el.rect
                );
                assert!(
                    y >= -0.5 && y + eh <= h + 0.5,
                    "{w}x{h} dark={dark}: {:?} {:?} vertical",
                    el.key,
                    el.rect
                );
            }
        }
    }
}
