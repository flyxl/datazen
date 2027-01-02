
use std::cell::RefCell;
use std::rc::Rc;

use rune::{col, Cx, El, Env, Runtime};

use datazen_ui::components::connection::batch_export_dialog::{DataExportCapability, DataFormat};
use datazen_ui::components::export::ExportColumnPicker;
use datazen_ui::i18n::t;
use datazen_ui::views::export_dialog::{
    build, ExportAction, ExportColumn, ExportResult, ExportScope, ExportStatus, ExportVm,
};

const MIN: (f32, f32) = (960.0, 640.0);
const DESIGN: (f32, f32) = (1440.0, 816.0);
const ROOT: &str = "content-view-export-dialog";

fn column(name: &str, pk: bool) -> ExportColumn {
    ExportColumn { name: name.to_owned(), data_type: "int".to_owned(), is_primary_key: pk }
}

fn base_vm() -> ExportVm {
    ExportVm {
        table_name: "users".to_owned(),
        verified_sql_update_available: true,
        columns: vec![column("id", true)],
        rows: vec![vec!["1".to_owned()], vec!["2".to_owned()]],
        db_session_id: Some("c1".to_owned()),
        selected_cols: vec!["id".to_owned()],
        scope: ExportScope::CurrentPage,
        format: DataFormat::Csv,
        ..Default::default()
    }
}

#[derive(Clone)]
struct Scene {
    vm: ExportVm,
    actions: Rc<RefCell<Vec<ExportAction>>>,
    dark: bool,
}

fn runtime(scene: Scene, size: (f32, f32)) -> Runtime<Scene> {
    let dark = scene.dark;
    let mut rt = Runtime::new(scene, view, size, Env { system_dark: dark, scale: 1.0 });
    rt.frame(0.0);
    rt
}

fn view(s: &Scene, _cx: &mut Cx<Scene>) -> El {
    let mut layer = Vec::new();
    let actions = s.actions.clone();
    let callback: Rc<dyn Fn(&mut Scene, ExportAction)> =
        Rc::new(move |state: &mut Scene, action: ExportAction| {
            match action {
                ExportAction::FormatSelectOpen(open) => state.vm.format_select_open = open,
                ExportAction::ScopeSelectOpen(open) => state.vm.scope_select_open = open,
                ExportAction::ToggleCommittedSnapshot => {
                    state.vm.committed_snapshot_selected = !state.vm.committed_snapshot_selected;
                    state.actions.borrow_mut().push(ExportAction::ToggleCommittedSnapshot);
                }
                other => state.actions.borrow_mut().push(other),
            }
            let _ = &actions;
        });
    let picker = ExportColumnPicker::new(
        s.vm.picker_columns(),
        |state: &Scene, name| state.vm.selected_cols.iter().any(|column| column == name),
        |state: &mut Scene, name| {
            state.vm.toggle_column(&name);
            state.actions.borrow_mut().push(ExportAction::ToggleColumn(name));
        },
        |state| {
            state.vm.select_all();
            state.actions.borrow_mut().push(ExportAction::SelectAll);
        },
        |state| {
            state.vm.clear_all();
            state.actions.borrow_mut().push(ExportAction::ClearAll);
        },
        |state| {
            state.vm.reset_default();
            state.actions.borrow_mut().push(ExportAction::ResetDefault);
        },
    )
    .key(format!("{ROOT}-columns"))
    .build(s, s.dark);
    build::<Scene>(&s.vm, Some(callback), picker, s.dark, &mut layer);
    col().w_full().h_full().children(layer)
}

fn scene(vm: ExportVm, dark: bool) -> Scene {
    Scene { vm, actions: Rc::new(RefCell::new(Vec::new())), dark }
}

fn has_key<S>(rt: &Runtime<S>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn text_of<S>(rt: &Runtime<S>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .and_then(|e| e.text)
        .unwrap_or_default()
}

fn click<S>(rt: &mut Runtime<S>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is laid out"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

fn assert_inside<S>(rt: &Runtime<S>, size: (f32, f32), label: &str) {
    let outside: Vec<String> = rt
        .elements()
        .iter()
        .filter(|e| {
            let r = e.rect;
            r[0] < -0.5 || r[1] < -0.5 || r[0] + r[2] > size.0 + 0.5 || r[1] + r[3] > size.1 + 0.5
        })
        .map(|e| format!("{} {:?}", e.key.as_deref().unwrap_or(&e.path), e.rect))
        .collect();
    assert!(outside.is_empty(), "{label}: {} node(s) outside {size:?}: {outside:?}", outside.len());
}


#[test]
fn format_options_keep_their_order_and_web_reasons() {
    let mut vm = base_vm();
    let options = vm.format_options();
    assert_eq!(
        options.iter().map(|o| o.format.value()).collect::<Vec<_>>(),
        vec!["csv", "json", "markdown", "xlsx", "parquet", "sql_insert", "sql_update"]
    );
    assert_eq!(vm.disabled_format_reasons(), vec!["export.formatDisabledParquetRustOnly"]);

    vm.scope = ExportScope::EntireTable;
    assert_eq!(
        vm.disabled_format_reasons(),
        vec!["export.formatDisabledWebSqlScope", "export.formatDisabledParquetRustOnly"]
    );

    vm.columns[0].is_primary_key = false;
    assert_eq!(
        vm.disabled_format_reasons(),
        vec![
            "export.formatDisabledWebSqlScope",
            "export.formatDisabledParquetRustOnly",
            "export.formatDisabledNoKey",
        ]
    );
}

#[test]
fn export_surfaces_share_one_form_status_vocabulary_with_old_public_names() {
    use datazen_ui::components::{
        connection::batch_export_dialog::BatchExportStatus,
        data_table::data_export_dialog::DataExportStatus,
        export::ExportFormStatus,
    };
    let states: [ExportFormStatus; 4] = [
        ExportStatus::Form, BatchExportStatus::Exporting,
        DataExportStatus::Success, ExportStatus::Aborted,
    ];
    assert_eq!(states, [ExportFormStatus::Form, ExportFormStatus::Exporting,
                        ExportFormStatus::Success, ExportFormStatus::Aborted]);
    assert_eq!(BatchExportStatus::default(), DataExportStatus::default());
    assert_eq!(ExportStatus::default(), ExportFormStatus::Form);
}

#[test]
fn object_and_grid_share_availability_but_not_their_format_scope_or_key_selection() {
    use datazen_ui::components::data_table::data_export_dialog_options::{
        build_format_options, ExportScope as GridScope,
    };
    for (scope, grid_scope) in [
        (ExportScope::CurrentPage, GridScope::CurrentPage),
        (ExportScope::Selected, GridScope::Selected),
        (ExportScope::EntireTable, GridScope::EntireTable),
    ] {
        for is_desktop in [false, true] {
            for key_selected in [false, true] {
                let mut vm = base_vm();
                vm.navigator = true;
                vm.is_desktop = is_desktop;
                vm.scope = scope;
                vm.selected_cols = if key_selected { vec!["id".to_owned()] } else { Vec::new() };
                let object = vm.format_options();
                let grid = build_format_options(grid_scope, is_desktop, key_selected);
                assert_eq!(object.len(), 7);
                assert_eq!(grid.len(), 8);
                assert!(!object.iter().any(|option| option.format == DataFormat::Tsv));
                assert!(grid.iter().any(|option| option.format == DataFormat::Tsv));
                for (left, right) in object.iter().zip(grid.iter().filter(|option| option.format != DataFormat::Tsv)) {
                    assert_eq!(left.format, right.format);
                    assert_eq!(left.disabled, right.disabled);
                    assert_eq!(left.reason_key, right.disabled_reason_key);
                }
                let update = object.iter().find(|option| option.format == DataFormat::SqlUpdate).unwrap();
                if !key_selected {
                    assert_eq!(update.reason_key, Some("export.formatDisabledNoKey"));
                }
            }
        }
    }
}

#[test]
fn desktop_entire_table_never_disables_xlsx_and_keeps_parquet() {
    let mut vm = base_vm();
    vm.is_desktop = true;
    vm.scope = ExportScope::EntireTable;
    let disabled: Vec<&str> = vm
        .format_options()
        .into_iter()
        .filter(|option| option.disabled)
        .map(|option| option.format.value())
        .collect();
    assert!(disabled.is_empty(), "desktop SQL entire-table serves every format");
}

#[test]
fn entire_table_scope_requires_a_session_and_capability() {
    let mut vm = base_vm();
    assert!(vm.allow_entire());
    let labels = vm.scope_labels();
    assert!(labels.iter().any(|(scope, _, _)| *scope == ExportScope::EntireTable));

    vm.db_session_id = None;
    assert!(!vm.allow_entire());
    vm.default_scope = Some(ExportScope::EntireTable);
    assert_eq!(vm.effective_scope(), ExportScope::CurrentPage, "a missing session falls back");

    let mut vm = base_vm();
    vm.capability = DataExportCapability::LoadedOnly;
    assert!(!vm.allow_entire());
    assert!(!vm.scope_labels().iter().any(|(scope, _, _)| *scope == ExportScope::EntireTable));
    vm.default_scope = Some(ExportScope::EntireTable);
    assert_eq!(vm.effective_scope(), ExportScope::CurrentPage);

    let mut vm = base_vm();
    vm.capability = DataExportCapability::None;
    assert!(vm.export_locked() && vm.export_disabled());
}


#[test]
fn row_count_follows_the_scope_and_selected_rows() {
    let mut vm = base_vm();
    assert_eq!(vm.row_count(), 2);
    vm.selected_rows = vec![1];
    vm.scope = ExportScope::Selected;
    assert_eq!(vm.row_count(), 1);
    vm.scope = ExportScope::EntireTable;
    vm.total_rows = Some(900);
    assert_eq!(vm.row_count(), 900, "entire-table uses the backend total");
}

#[test]
fn column_selection_toggles_and_reset_rules() {
    let mut vm = base_vm();
    vm.columns = vec![column("id", true), column("name", false)];
    vm.select_all();
    assert_eq!(vm.selected_cols, vec!["id", "name"]);
    vm.toggle_column("name");
    assert_eq!(vm.selected_cols, vec!["id"]);
    assert!(!vm.export_disabled(), "one selected column is enough");
    vm.clear_all();
    assert!(vm.export_disabled(), "no selected columns disables export");
    vm.reset_default();
    assert_eq!(vm.selected_cols, vec!["id", "name"]);
}


#[test]
fn export_results_drive_the_four_states() {
    let mut vm = base_vm();
    vm.begin_export();
    assert_eq!(vm.status, ExportStatus::Exporting);
    vm.apply_result(ExportResult::Cancelled);
    assert_eq!(vm.status, ExportStatus::Form);
    vm.begin_export();
    vm.apply_result(ExportResult::Aborted { partial_deleted: true });
    assert_eq!(vm.status, ExportStatus::Aborted);
    assert!(vm.partial_deleted && !vm.cancelling);
    vm.begin_export();
    vm.apply_result(ExportResult::Failed("boom".to_owned()));
    assert_eq!(vm.status, ExportStatus::Form);
    assert_eq!(vm.error, "boom");
    vm.begin_export();
    vm.apply_result(ExportResult::Success);
    assert_eq!(vm.status, ExportStatus::Success);
}

#[test]
fn success_and_aborted_footer_and_keys() {
    let mut vm = base_vm();
    vm.status = ExportStatus::Success;
    let rt = runtime(scene(vm, true), DESIGN);
    assert!(has_key(&rt, &format!("{ROOT}-success")));
    assert!(has_key(&rt, &format!("{ROOT}-confirm")));
    assert!(!has_key(&rt, &format!("{ROOT}-format")));

    let mut vm = base_vm();
    vm.status = ExportStatus::Aborted;
    vm.partial_deleted = true;
    let rt = runtime(scene(vm, true), DESIGN);
    assert_eq!(text_of(&rt, &format!("{ROOT}-aborted-text")), t("export.cancelledPartialDeleted"));
}

#[test]
fn form_pins_keys_and_buttons_emit_actions() {
    let mut rt = runtime(scene(base_vm(), true), DESIGN);
    for key in [
        ROOT,
        &format!("{ROOT}-body"),
        &format!("{ROOT}-format-trigger"),
        &format!("{ROOT}-scope-trigger"),
        &format!("{ROOT}-columns"),
        &format!("{ROOT}-columns-column-id-checkbox"),
        &format!("{ROOT}-columns-column-id-pk"),
        &format!("{ROOT}-columns-column-id-type"),
        &format!("{ROOT}-summary"),
        &format!("{ROOT}-confirm"),
        &format!("{ROOT}-cancel"),
        &format!("{ROOT}-close"),
    ] {
        assert!(has_key(&rt, key), "{key} is mounted");
    }
    click(&mut rt, &format!("{ROOT}-confirm"));
    click(&mut rt, &format!("{ROOT}-cancel"));
    let actions = rt.state.actions.borrow().clone();
    assert_eq!(actions, vec![ExportAction::Export, ExportAction::Close]);
}

#[test]
fn real_shared_picker_keeps_selected_keys_and_column_order() {
    let mut vm = base_vm();
    vm.navigator = true;
    vm.is_desktop = true;
    vm.scope = ExportScope::EntireTable;
    vm.columns.push(column("email", false));
    let mut rt = runtime(scene(vm, true), DESIGN);

    click(&mut rt, &format!("{ROOT}-columns-clear-all"));
    assert!(rt.state.vm.selected_cols.is_empty());
    assert!(rt.state.vm.export_disabled());
    click(&mut rt, &format!("{ROOT}-columns-column-email-checkbox"));
    assert_eq!(rt.state.vm.selected_cols, ["email"]);
    let update = rt.state.vm.format_options().into_iter()
        .find(|option| option.format == DataFormat::SqlUpdate).unwrap();
    assert_eq!(update.reason_key, Some("export.formatDisabledNoKey"));

    click(&mut rt, &format!("{ROOT}-columns-column-id-name"));
    assert!(rt.state.vm.selected_cols.iter().any(|column| column == "id"));
    let update = rt.state.vm.format_options().into_iter()
        .find(|option| option.format == DataFormat::SqlUpdate).unwrap();
    assert!(!update.disabled);
    click(&mut rt, &format!("{ROOT}-columns-reset-default"));
    assert_eq!(rt.state.vm.selected_cols, ["id", "email"]);
    assert_eq!(rt.state.actions.borrow().as_slice(), &[
        ExportAction::ClearAll, ExportAction::ToggleColumn("email".into()),
        ExportAction::ToggleColumn("id".into()), ExportAction::ResetDefault,
    ]);
}


#[test]
fn real_export_dialog_requests_work_without_faking_a_completion() {
    let mut rt = runtime(scene(base_vm(), true), DESIGN);
    assert!(has_key(&rt, ROOT), "live reused export form mounts");
    assert!(has_key(&rt, &format!("{ROOT}-format-trigger")));
    assert_eq!(rt.state.vm.table_name, "users");
    click(&mut rt, &format!("{ROOT}-confirm"));
    assert_eq!(
        rt.state.actions.borrow().as_slice(),
        &[ExportAction::Export],
        "confirm requests the native host job, not an invented close/success"
    );
    assert!(has_key(&rt, ROOT));
    click(&mut rt, &format!("{ROOT}-cancel"));
    assert_eq!(
        rt.state.actions.borrow().as_slice(),
        &[ExportAction::Export, ExportAction::Close]
    );
}

#[test]
fn form_geometry_fits_both_sizes_and_both_palettes() {
    for size in [MIN, DESIGN] {
        for dark in [true, false] {
            let rt = runtime(scene(base_vm(), dark), size);
            assert_inside(&rt, size, &format!("{size:?} dark={dark}"));
        }
    }
}

#[test]
fn format_select_shows_the_option_label_not_the_wire_value() {
    let mut vm = base_vm();
    vm.format_select_open = true;
    let rt = runtime(scene(vm, true), DESIGN);
    let option0 = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("option0"));
    assert_eq!(option0.as_ref().and_then(|e| e.label.as_deref()), Some("CSV"), "option-label CSV");
    assert!(
        option0.is_some_and(|e| e.item_selected),
        "option-label CSV is the current selection, not the wire value"
    );
}

#[test]
fn scope_select_shows_the_localized_current_label() {
    let mut vm = base_vm();
    vm.scope_select_open = true;
    let rt = runtime(scene(vm, true), DESIGN);
    let expected = format!("{} (2 {})", t("export.currentPage"), t("common.rows"));
    assert_eq!(
        rt.elements().into_iter().find(|e| e.key.as_deref() == Some("option0")).and_then(|e| e.label).as_deref(),
        Some(expected.as_str())
    );
    assert!(
        rt.elements().into_iter().find(|e| e.key.as_deref() == Some("option0")).is_some_and(|e| e.item_selected),
        "the scope select's current value is the localized label"
    );
}

#[test]
fn selects_open_their_option_lists_and_write_back_a_choice() {
    let mut rt = runtime(scene(base_vm(), true), DESIGN);
    assert!(!has_key(&rt, "option0"), "closed selects mount no option list");
    click(&mut rt, &format!("{ROOT}-format-trigger"));
    assert!(has_key(&rt, "option0"), "the format select must open its option list");
    assert!(rt.state.vm.format_select_open);

    click(&mut rt, "option1");
    assert!(
        rt.state.actions.borrow().contains(&ExportAction::SetFormat(DataFormat::Json)),
        "choosing an option emits the wire-value format back to the host"
    );
    assert!(!rt.state.vm.format_select_open, "a choice closes the format list");

    click(&mut rt, &format!("{ROOT}-scope-trigger"));
    assert!(has_key(&rt, "option0"), "the scope select must open its option list");
    assert!(rt.state.vm.scope_select_open);
    click(&mut rt, "option2");
    assert!(
        rt.state.actions.borrow().contains(&ExportAction::SetScope(ExportScope::EntireTable))
    );
    assert!(!rt.state.vm.scope_select_open);
}

#[test]
fn committed_snapshot_choice_is_explicit_navigator_only_and_preserves_key_guard() {
    let mut vm = base_vm();
    vm.navigator = true;
    vm.is_desktop = true;
    vm.scope = ExportScope::EntireTable;
    vm.verified_sql_update_available = false;
    vm.committed_snapshot_available = true;
    vm.columns.push(column("tenant", true));
    vm.columns.push(column("payload", false));
    vm.select_all();
    let enabled = |vm: &ExportVm| vm.format_options().iter()
        .any(|option| option.format == DataFormat::SqlUpdate && !option.disabled);
    assert!(!enabled(&vm));
    for size in [MIN, DESIGN] {
        let mut rt = runtime(scene(vm.clone(), true), size);
        let key = format!("{ROOT}-committed-snapshot");
        assert!(has_key(&rt, &key));
        assert_eq!(text_of(&rt, &format!("{ROOT}-committed-snapshot-description")), t("export.committedSnapshotDescription"));
        click(&mut rt, &key);
        assert!(rt.state.vm.committed_snapshot());
        assert!(enabled(&rt.state.vm));
        assert_eq!(rt.state.vm.format, DataFormat::Csv);
        rt.state.vm.format = DataFormat::SqlUpdate;
        assert!(!rt.state.vm.export_disabled());
        rt.state.vm.toggle_column("tenant");
        assert!(rt.state.vm.export_disabled());
        rt.state.vm.toggle_column("tenant");
        rt.state.vm.toggle_column("payload");
        assert!(rt.state.vm.export_disabled());
        rt.state.vm.select_all();
        rt.state.vm.reset_on_open();
        assert!(!rt.state.vm.committed_snapshot());
        assert!(rt.state.vm.export_disabled());
    }
    vm.navigator = false;
    vm.committed_snapshot_selected = true;
    let rt = runtime(scene(vm, true), DESIGN);
    assert!(!has_key(&rt, &format!("{ROOT}-committed-snapshot")));
    assert!(!rt.state.vm.committed_snapshot());
    assert!(!enabled(&rt.state.vm));
}
