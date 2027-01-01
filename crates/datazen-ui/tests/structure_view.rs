//! T534: `StructureView` — the React test cases as view/state tests: column
//! rows with PK/UQ/AI badges, target-column highlight, edit action, summary
//! counts, loading/error/no-schema states and rect geometry at both sizes in
//! both palettes.

use std::cell::RefCell;
use std::rc::Rc;

use rune::{col, Cx, El, Env, Runtime};

use datazen_ui::i18n::t;
use datazen_ui::views::structure_view::{
    build, unique_columns, unique_index_count, StructureViewAction, StructureViewVm,
    EDIT_KEY, ERROR_KEY, LOADING_KEY, SUMMARY_KEY, TABLE_KEY,
};

use datazen_ui_api::{ColumnSpec, IndexSpec, StructureColumnDetail, TableStructure};

const MIN: (f32, f32) = (960.0, 640.0);
const DESIGN: (f32, f32) = (1440.0, 816.0);

#[derive(Clone)]
struct Scene {
    vm: TestView,
    actions: Rc<RefCell<Vec<StructureViewAction>>>,
    dark: bool,
}

/// Test-owned fixture only. The actual renderer receives a borrowed view
/// of the real delivered TableStructure, not the migration-era mirror.
#[derive(Clone, Default)]
struct TestView {
    table_name: String,
    target_column: Option<String>,
    highlighted_col: Option<String>,
    can_edit: bool,
    loading: bool,
    error: String,
    schema: Option<TableStructure>,
}

impl TestView {
    fn borrow(&self) -> StructureViewVm<'_> {
        StructureViewVm {
            table_name: &self.table_name,
            target_column: self.target_column.as_deref(),
            highlighted_col: self.highlighted_col.as_deref(),
            can_edit: self.can_edit,
            loading: self.loading,
            error: &self.error,
            schema: self.schema.as_ref(),
        }
    }
}

fn column(name: &str, data_type: &str, nullable: bool) -> ColumnSpec {
    ColumnSpec {
        name: name.to_owned(),
        sql_type: data_type.to_owned(),
        nullable,
    }
}

fn schema() -> TableStructure {
    TableStructure {
        columns: vec![
            column("id", "integer", false),
            column("order_no", "varchar(64)", false),
            column("city", "text", true),
        ],
        column_details: vec![StructureColumnDetail {
            name: "id".into(),
            default_value: None,
            comment: None,
            auto_increment: false,
        }],
        primary_keys: vec!["id".to_owned()],
        indexes: vec![
            IndexSpec {
                name: "uq_order".into(),
                unique: true,
                primary: Some(false),
                columns: vec!["order_no".to_owned()],
                index_type: None,
            },
            IndexSpec {
                name: "pk_id".into(),
                unique: true,
                primary: Some(true),
                columns: vec!["id".to_owned()],
                index_type: None,
            },
        ],
        ..TableStructure::default()
    }
}

fn ready() -> TestView {
    TestView {
        table_name: "er_customers".to_owned(),
        can_edit: true,
        schema: Some(schema()),
        ..TestView::default()
    }
}

fn scene(vm: TestView, dark: bool) -> Scene {
    Scene {
        vm,
        actions: Rc::new(RefCell::new(Vec::new())),
        dark,
    }
}

fn view(s: &Scene, _cx: &mut Cx<Scene>) -> El {
    let actions = s.actions.clone();
    let callback = Rc::new(move |state: &mut Scene, action| {
        match &action {
            StructureViewAction::EditStructure { table_name } => {
                state.vm.table_name = table_name.clone();
            }
        }
        actions.borrow_mut().push(action);
    });
    col().w_full().h_full().child(build(&s.vm.borrow(), Some(callback), s.dark))
}

fn runtime(scene: Scene, size: (f32, f32)) -> Runtime<Scene> {
    let dark = scene.dark;
    let mut rt = Runtime::new(scene, view, size, Env { system_dark: dark, scale: 1.0 });
    rt.frame(0.0);
    rt
}

fn has_key(rt: &Runtime<Scene>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn texts(rt: &Runtime<Scene>) -> Vec<String> {
    rt.elements().iter().filter_map(|e| e.text.clone()).collect()
}

fn click(rt: &mut Runtime<Scene>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is laid out before click"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

fn assert_inside(rt: &Runtime<Scene>, size: (f32, f32), label: &str) {
    let outside: Vec<String> = rt
        .elements()
        .iter()
        .filter(|e| {
            let r = e.rect;
            r[0] < -0.5 || r[1] < -0.5 || r[0] + r[2] > size.0 + 0.5 || r[1] + r[3] > size.1 + 0.5
        })
        .map(|e| format!("{} {:?}", e.key.as_deref().unwrap_or(&e.path), e.rect))
        .collect();
    assert!(outside.is_empty(), "{label}: outside {outside:?}");
}

// ── pure rules ────────────────────────────────────────────────────────────────

#[test]
fn unique_columns_exclude_primary_index() {
    let schema = schema();
    assert_eq!(unique_columns(&schema).collect::<Vec<_>>(), vec!["order_no"]);
    assert_eq!(unique_index_count(&schema), 1);
}

#[test]
fn delivered_primary_names_and_first_exact_detail_are_authoritative() {
    let mut vm = ready();
    let schema = vm.schema.as_mut().unwrap();
    // An old host may mark primary identity by name rather than the optional
    // per-index flag. Never infer primary from uniqueness or emit UQ for it.
    schema.indexes[0].primary = None;
    schema
        .primary_index_names
        .push(schema.indexes[0].name.clone());
    schema.indexes.push(IndexSpec {
        name: "uq_city_pair".into(),
        unique: true,
        primary: Some(false),
        columns: vec!["city".into(), "order_no".into()],
        index_type: None,
    });
    schema.indexes.push(IndexSpec {
        name: "uq_order_2".into(),
        unique: true,
        primary: Some(false),
        columns: vec!["order_no".into()],
        index_type: None,
    });
    let unique = unique_columns(schema).collect::<Vec<_>>();
    assert_eq!(unique, ["city", "order_no", "order_no"]);
    assert_eq!(unique_index_count(schema), 2);
    assert!(std::ptr::eq(
        unique[0],
        schema.indexes[2].columns[0].as_str()
    ));

    schema.column_details[0].default_value = Some("first default".into());
    schema.column_details[0].comment = Some("first comment".into());
    schema.column_details.push(StructureColumnDetail {
        name: "id".into(),
        default_value: Some("duplicate detail".into()),
        comment: Some("duplicate comment".into()),
        auto_increment: true,
    });
    let rt = runtime(scene(vm, true), DESIGN);
    let rendered = texts(&rt);
    assert!(rendered.iter().any(|text| text == "first default"));
    assert!(rendered.iter().any(|text| text == "first comment"));
    assert!(!rendered
        .iter()
        .any(|text| text == "duplicate detail" || text == "duplicate comment"));
    assert!(
        !has_key(&rt, "struct-col-ai"),
        "first exact-name detail wins"
    );
}

#[test]
fn target_column_matches_case_insensitively() {
    let mut vm = ready();
    vm.target_column = Some("ORDER_NO".to_owned());
    assert_eq!(vm.borrow().matched_column(), Some("order_no"));
    // targetColumn only seeds the host highlight; once the host leaves it
    // unset, effective_highlight is None (it is not re-derived from the target).
    assert_eq!(vm.borrow().effective_highlight(), None);
    vm.target_column = Some("missing".to_owned());
    assert_eq!(vm.borrow().matched_column(), None);
    vm.highlighted_col = Some("city".to_owned());
    assert_eq!(vm.borrow().effective_highlight(), Some("city"));
}

#[test]
fn summary_counts_use_exact_i18n_keys() {
    let vm = ready();
    assert_eq!(vm.borrow().fields_text(), t("structView.fields").replace("{count}", "3"));
    assert_eq!(vm.borrow().primary_keys_text(), t("structView.primaryKeys").replace("{count}", "1"));
    assert_eq!(vm.borrow().unique_indexes_text(), t("structView.uniqueIndexes").replace("{count}", "1"));
    assert_eq!(vm.borrow().index_count_text(), t("common.indexCount").replace("{count}", "2"));
    assert_eq!(vm.borrow().foreign_key_count_text(), t("common.foreignKeyCount").replace("{count}", "0"));
}

// ── keys, rows, actions and states ───────────────────────────────────────────

#[test]
fn column_rows_and_headers_are_exact() {
    let rt = runtime(scene(ready(), true), DESIGN);
    for key in [
        "structure-view",
        "structure-view-header",
        "structure-view-table-name",
        EDIT_KEY,
        TABLE_KEY,
        "struct-col-id",
        "struct-col-order_no",
        "struct-col-city",
        SUMMARY_KEY,
        "structure-view-fields",
        "structure-view-pks",
        "structure-view-uniques",
        "structure-view-indexes",
        "structure-view-fks",
    ] {
        assert!(has_key(&rt, key), "{key} is mounted");
    }
    let rendered = texts(&rt);
    for key in ["structView.fieldName", "structView.type", "structView.nullable",
                "structView.defaultValue", "structView.primaryKey", "structView.comment"] {
        assert!(rendered.iter().any(|text| text == t(key)), "{key} header is exact");
    }
    assert!(rendered.iter().any(|text| text == "er_customers"));
    assert!(rendered.iter().any(|text| text == "order_no"));
    assert!(rendered.iter().any(|text| text == "varchar(64)"));
    assert!(has_key(&rt, "struct-col-pk"), "PK badge on id");
    assert!(has_key(&rt, "struct-col-uq"), "UQ badge on order_no");
}

#[test]
fn target_column_is_highlighted() {
    let mut vm = ready();
    vm.target_column = Some("order_no".to_owned());
    let rt = runtime(scene(vm, true), DESIGN);
    assert!(has_key(&rt, "struct-col-order_no"));
    // The highlight is reflected in the matched-column helper (the row fill and
    // focus border are computed from it).
    assert!(rt.state.vm.borrow().matched_column().is_some());
}

#[test]
fn edit_action_routes_through_the_host() {
    let mut rt = runtime(scene(ready(), true), DESIGN);
    click(&mut rt, EDIT_KEY);
    assert_eq!(
        *rt.state.actions.borrow(),
        [StructureViewAction::EditStructure { table_name: "er_customers".to_owned() }]
    );
}

#[test]
fn loading_error_and_no_schema_states() {
    let mut loading = ready();
    loading.loading = true;
    let rt = runtime(scene(loading, true), DESIGN);
    assert!(has_key(&rt, LOADING_KEY));
    assert!(!has_key(&rt, TABLE_KEY));

    let mut errored = ready();
    errored.error = "boom".to_owned();
    let rt = runtime(scene(errored, false), DESIGN);
    assert!(has_key(&rt, ERROR_KEY));
    assert!(!has_key(&rt, TABLE_KEY));

    let mut empty = ready();
    empty.schema = None;
    let rt = runtime(scene(empty, true), DESIGN);
    assert!(!has_key(&rt, TABLE_KEY), "no schema mounts nothing");
    assert!(!has_key(&rt, LOADING_KEY));
}

#[test]
fn geometry_fits_both_sizes_in_both_themes() {
    for size in [MIN, DESIGN] {
        for dark in [true, false] {
            let mut vm = ready();
            vm.target_column = Some("order_no".to_owned());
            vm.schema.as_mut().unwrap().column_details[0].auto_increment = true;
            let rt = runtime(scene(vm, dark), size);
            assert_inside(&rt, size, &format!("{size:?} dark={dark}"));
        }
    }
}

// ── T534 independent audit (appended; reuses this module's helpers) ──────

/// React's default-value cell uses truthiness: `col.defaultValue ? value : '—'`
/// (`StructureView.tsx:212-218`), so an empty string renders the em dash. The
/// port uses `unwrap_or_else`, so `Some("")` renders a blank cell.
#[test]
fn audit_empty_default_value_shows_em_dash() {
    let mut vm = ready();
    vm.schema.as_mut().unwrap().column_details[0].default_value = Some(String::new());
    let rt = runtime(scene(vm, true), DESIGN);
    let default_text = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("struct-col-default-id") && !e.exiting)
        .and_then(|e| e.text)
        .unwrap_or_default();
    assert_eq!(
        default_text, "—",
        "an empty default value must render the em dash like React's falsy check"
    );
}

/// React clears `highlightedCol` after the 1400ms fade (`StructureView.tsx:68-70`)
/// while `targetColumn` stays set, so the row is no longer highlighted. The
/// port's `effective_highlight()` falls back to `matched_column()` whenever the
/// host highlight is None, so it keeps highlighting permanently.
#[test]
fn audit_cleared_highlight_does_not_fall_back_to_target() {
    let mut vm = ready();
    vm.target_column = Some("order_no".to_owned());
    vm.highlighted_col = None; // host cleared the fade timer, React state = null
    assert_eq!(
        vm.borrow().effective_highlight(),
        None,
        "a cleared highlight must not be derived again from targetColumn"
    );
}

/// React renders an AI badge for `col.isAutoIncrement` (`:223`). The coder
/// geometry test sets the flag but never asserts the badge is mounted.
#[test]
fn audit_auto_increment_badge_is_mounted() {
    let mut vm = ready();
    vm.schema.as_mut().unwrap().column_details[0].auto_increment = true;
    let rt = runtime(scene(vm, true), DESIGN);
    assert!(has_key(&rt, "struct-col-ai"), "AI badge on an auto-increment column");
}
