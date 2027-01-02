//! T448: `windows/connection/IndexesView.tsx` — exact keys/i18n, six-column
//! rows and unique/primary flags, create/drop actions through the host port,
//! the empty/loading/error branches and rect geometry at both window sizes in
//! both themes. Every command is recorded as an [`IndexesAction`]; no fake IPC.

use std::cell::RefCell;
use std::rc::Rc;

use rune::{col, Cx, El, Env, Runtime};

use datazen_ui::i18n::t;
use datazen_ui::relation_metadata::{ColumnSchema, IndexInfo};
use datazen_ui::views::indexes_view::{
    build, IndexesAction, IndexesActionFn, IndexesHostPort, IndexesIdentity,
    IndexesViewState, IndexesNameEditFn, CREATE_KEY, DELETE_KEY, EMPTY_KEY, ERROR_KEY, HEADER_KEY,
    LOADING_KEY, ROOT_KEY, TABLE_KEY,
};

const MIN: (f32, f32) = (960.0, 640.0);
const DESIGN: (f32, f32) = (1440.0, 816.0);

#[path = "indexes_view/connected_fixture.rs"]
mod connected_fixture;

#[test]
fn connected_live_actions_header_keeps_the_existing_action_owner() {
    let mut mounted = connected_fixture::Mounted::loaded(MIN, false, connected_fixture::structure());
    mounted.expect_text("connected-index-header-actions", t("indexes.colActions"));
    assert!(mounted.has("idx-delete-index-idx_users_email"));
    assert!(!mounted.has("idx-delete-index-users_pkey"));
    assert!(!mounted.has("idx-delete-index-idx_unknown"));
    mounted.set_safe(true);
    assert!(!mounted.has("connected-index-header-actions"));
    assert!(!mounted.has("idx-delete-index-idx_users_email"));
    mounted.expect_text("connected-index-name-1", "idx_users_email");
    mounted.no_submit();
}

#[test]
fn connected_empty_worker_error_preserves_the_translated_failure_and_retry() {
    let mut mounted = connected_fixture::Mounted::new(MIN, false);
    assert!(mounted.has("idx-loading"));
    let old = mounted.generation();
    mounted.deliver(Err(String::new()));
    mounted.expect_text("idx-error-text", t("indexes.loadFailed"));
    mounted.press("idx-retry");
    assert!(mounted.has("idx-loading"));
    assert_ne!(mounted.generation(), old);
    mounted.deliver_generation(old, Err("stale error".into()));
    assert!(mounted.has("idx-loading"));
    mounted.deliver(Ok(datazen_ui_api::TableStructure::default()));
    mounted.expect_text("indexes-empty", t("indexes.noIndexes"));
    assert!(mounted.has("idx-create-first"));
    assert!(!mounted.has("idx-error"));
    mounted.no_submit();
}


#[test]
fn mounted_indexes_distinguish_loading_failure_and_loaded_empty() {
    use datazen_ui::test_support::{
        runtime, AdapterDelivery, AdapterJob, Catalog, ColumnFilter, ColumnSort, ConnectionProfile,
        DatabaseNode, DesktopAdapter, SchemaNode, TablePage, TableStructure, WorkspaceApi,
    };

    struct StructurePort;
    datazen_ui_api::default_desktop_ports!(StructurePort);

    impl datazen_ui_api::ports::ConnectionPort for StructurePort {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(Vec::new())
        }
    }

    impl datazen_ui_api::ports::TablePort for StructurePort {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            Err("not a host page fixture".into())
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            Err("not a write fixture".into())
        }
    }

    impl DesktopAdapter for StructurePort {
        fn begin_job(&mut self, job: AdapterJob) -> bool {
            matches!(job, AdapterJob::ReadStructure { .. })
        }
    }

    let mut rt = runtime();
    rt.state.workspace.connect("local").unwrap();
    rt.state.desktop_connection = Some("local".into());
    rt.state.desktop_catalog = Some(Catalog {
        databases: vec![DatabaseNode {
            name: "app_db".into(),
            schemas: vec![SchemaNode {
                name: "public".into(),
                tables: vec!["customers".into()],
                views: Vec::new(),
            }],
        }],
    });
    rt.state.navigator_value_search_session_generation = Some(7);
    rt.state.desktop = Box::new(StructurePort);
    rt.state.open_table_tab("customers").unwrap();
    rt.frame(0.0);
    let (x, y) = rt.find("view-indexes").expect("indexes tab");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert!(rt.find(LOADING_KEY).is_some());
    assert!(rt.find("indexes-list").is_none());

    let generation = rt.state.structures["customers"].generation;
    rt.state.deliver_host_job(AdapterDelivery::StructureRead {
        generation,
        table: "customers".into(),
        structure: Err("test metadata failure".into()),
    });
    rt.invalidate();
    rt.frame(0.0);
    assert!(rt.find(ERROR_KEY).is_some());
    assert!(rt.find("indexes-list").is_none());
    let (x, y) = rt.find("idx-retry").expect("retry control");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert!(rt.find(LOADING_KEY).is_some());
    let retry = rt.state.structures["customers"].generation;
    assert_ne!(retry, generation);
    rt.state.deliver_host_job(AdapterDelivery::StructureRead {
        generation: retry,
        table: "customers".into(),
        structure: Ok(TableStructure::default()),
    });
    rt.invalidate();
    rt.frame(0.0);
    assert!(rt.find("indexes-list").is_some());
    assert!(rt.find("indexes-empty").is_some());
    assert!(rt.find(LOADING_KEY).is_none());
    assert!(rt.find(ERROR_KEY).is_none());
    assert!(rt.find("index-row-0").is_none());
}

#[derive(Clone)]
struct Scene {
    identity: IndexesIdentity,
    vm: IndexesViewState,
    actions: Rc<RefCell<Vec<IndexesAction>>>,
    navigated: Rc<RefCell<Vec<String>>>,
    dark: bool,
    no_port: bool,
}

fn identity() -> IndexesIdentity {
    IndexesIdentity {
        table_name: "users".to_owned(),
        safe_mode: false,
    }
}

fn index(
    name: &str,
    columns: &[&str],
    unique: bool,
    primary: bool,
    kind: Option<&str>,
) -> IndexInfo {
    IndexInfo {
        name: name.to_owned(),
        columns: columns.iter().map(|c| (*c).to_owned()).collect(),
        is_unique: unique,
        is_primary: primary,
        index_type: kind.map(|k| k.to_owned()),
    }
}

fn column(name: &str, data_type: &str) -> ColumnSchema {
    ColumnSchema {
        name: name.to_owned(),
        data_type: data_type.to_owned(),
        ..Default::default()
    }
}

fn scene(state: IndexesViewState, dark: bool) -> Scene {
    Scene {
        identity: identity(),
        vm: state,
        actions: Rc::new(RefCell::new(Vec::new())),
        navigated: Rc::new(RefCell::new(Vec::new())),
        dark,
        no_port: false,
    }
}

fn table_state() -> IndexesViewState {
    IndexesViewState {
        indexes: vec![
            index("users_pkey", &["id"], true, true, Some("btree")),
            index("idx_users_email", &["email"], true, false, None),
            index("idx_users_name", &["name"], false, false, Some("hash")),
        ],
        columns: vec![
            column("id", "integer"),
            column("email", "text"),
            column("name", "text"),
        ],
        ..Default::default()
    }
}

fn view(s: &Scene, _cx: &mut Cx<Scene>) -> El {
    let mut layer = Vec::new();
    if s.no_port {
        build::<Scene>(
            &s.identity,
            &s.vm,
            &IndexesHostPort::<Scene>::default(),
            None,
            s.dark,
            &mut layer,
        );
        return col().w_full().h_full().children(layer);
    }
    let actions = s.actions.clone();
    let table_name = s.identity.table_name.clone();
    let on_action: IndexesActionFn<Scene> = Rc::new(move |state: &mut Scene, action| {
        state.vm.reduce(&action, &table_name);
        actions.borrow_mut().push(action);
    });
    let navigated = s.navigated.clone();
    let on_edit: Rc<dyn Fn(&mut Scene, &str)> = Rc::new(move |_state: &mut Scene, name| {
        navigated.borrow_mut().push(name.to_owned());
    });
    let host = IndexesHostPort {
        on_action: Some(on_action),
        on_edit_structure: Some(on_edit),
    };
    let vm_edit: IndexesNameEditFn<Scene> = Rc::new(|s: &mut Scene, table| s.vm.edit_name(table));
    build::<Scene>(&s.identity, &s.vm, &host, Some(vm_edit), s.dark, &mut layer);
    col().w_full().h_full().children(layer)
}

fn settle(rt: &mut Runtime<Scene>) {
    // Rune fades newly mounted modal panels in; let the entrance finish so the
    // dialog's controls are fully opaque and take pointer events.
    for _ in 0..120 {
        rt.frame(1.0 / 60.0);
    }
}

fn runtime(scene: Scene, size: (f32, f32)) -> Runtime<Scene> {
    let dark = scene.dark;
    let mut rt = Runtime::new(
        scene,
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

fn has_key(rt: &Runtime<Scene>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn text_of(rt: &Runtime<Scene>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .and_then(|e| e.text)
        .unwrap_or_default()
}

fn press(rt: &mut Runtime<Scene>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is laid out"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn all_actions(rt: &Runtime<Scene>) -> Vec<IndexesAction> {
    rt.state.actions.borrow().clone()
}

#[test]
fn the_six_headers_and_count_are_the_exact_react_copy() {
    let mut rt = runtime(scene(table_state(), true), DESIGN);
    rt.frame(0.0);
    let expected = [
        t("indexes.colName"),
        t("indexes.colColumns"),
        t("indexes.colType"),
        t("indexes.colUnique"),
        t("indexes.colPrimary"),
        t("indexes.colActions"),
    ];
    for (at, title) in expected.iter().enumerate() {
        assert_eq!(
            text_of(&rt, &format!("idx-head-{at}")),
            *title,
            "header {at} uses the React i18n key"
        );
    }
    assert_eq!(
        text_of(&rt, "idx-title"),
        "users",
        "the table name is the title"
    );
    let count = t("common.indexCount").replace("{count}", "3");
    assert_eq!(
        text_of(&rt, "idx-count"),
        count,
        "the count uses common.indexCount"
    );
    assert_eq!(
        text_of(&rt, "idx-new-index-label"),
        t("common.newIndex"),
        "the new-index button uses common.newIndex"
    );
    for key in [
        ROOT_KEY,
        HEADER_KEY,
        TABLE_KEY,
        "idx-head",
        "idx-row-users_pkey",
    ] {
        assert!(has_key(&rt, key), "{key} is composed");
    }
}

#[test]
fn rows_carry_columns_flags_and_a_default_type_badge() {
    let rt = runtime(scene(table_state(), false), MIN);
    assert_eq!(
        text_of(&rt, "idx-name-idx_users_email"),
        "idx_users_email",
        "the name cell shows the index name"
    );
    assert_eq!(
        text_of(&rt, "idx-unique-idx_users_email"),
        "YES",
        "the unique flag renders YES for a unique index"
    );
    assert_eq!(
        text_of(&rt, "idx-unique-idx_users_name"),
        "NO",
        "the unique flag renders NO for a non-unique index"
    );
    assert_eq!(
        text_of(&rt, "idx-primary-users_pkey"),
        "YES",
        "the primary flag renders YES for the primary index"
    );
    assert_eq!(
        text_of(&rt, "idx-primary-idx_users_email"),
        "NO",
        "the primary flag renders NO for a secondary index"
    );
    assert!(
        has_key(&rt, "idx-column-idx_users_email-0"),
        "the column chip is composed"
    );
    // React's `idx.indexType ?? 'btree'`: a missing type shows btree.
    let badge_types: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("idx-type-text-"))
        })
        .filter_map(|e| e.text)
        .collect();
    assert!(
        badge_types.contains(&"btree".to_owned()),
        "a missing indexType falls back to btree"
    );
    assert!(
        badge_types.contains(&"hash".to_owned()),
        "an explicit indexType is shown verbatim"
    );
}

#[test]
fn delete_is_hidden_for_primary_indexes_and_emits_a_request() {
    let mut rt = runtime(scene(table_state(), true), DESIGN);
    rt.frame(0.0);
    assert!(
        has_key(&rt, "idx-delete-index-idx_users_email"),
        "a secondary index can be deleted"
    );
    assert!(
        !has_key(&rt, "idx-delete-index-users_pkey"),
        "the primary index never offers a delete button"
    );
    press(&mut rt, "idx-delete-index-idx_users_email");
    assert!(
        all_actions(&rt).contains(&IndexesAction::RequestDelete("idx_users_email".to_owned())),
        "pressing the row trash requests the matching delete target"
    );
    assert!(
        has_key(&rt, DELETE_KEY),
        "the request opens the confirm dialog"
    );
    assert_eq!(
        text_of(&rt, "idx-delete-title"),
        t("indexes.confirmDeleteTitle"),
        "the confirm title uses the React key"
    );
    let message = t("indexes.confirmDeleteMsg").replace("{name}", "idx_users_email");
    assert_eq!(
        text_of(&rt, "idx-delete-msg"),
        message,
        "the confirm message carries the name"
    );
}

#[test]
fn the_delete_confirm_emits_only_the_typed_drop_intent() {
    let mut state = table_state();
    state.delete_target = Some("idx_users_email".to_owned());
    let mut rt = runtime(scene(state, false), MIN);
    rt.frame(0.0);
    press(&mut rt, "idx-delete-confirm");
    let actions = all_actions(&rt);
    assert!(
        actions.iter().any(|action| matches!(
            action,
            IndexesAction::DropIndex
        )),
        "the host plans the exact confirmed index, not a UI-generated SQL string; got {actions:?}"
    );
}

#[test]
fn safe_mode_never_emits_a_drop_command() {
    let mut scene = scene(table_state(), true);
    scene.identity.safe_mode = true;
    scene.vm.delete_target = Some("idx_users_email".to_owned());
    let mut rt = runtime(scene, MIN);
    rt.frame(0.0);
    assert!(
        !has_key(&rt, "idx-delete-index-idx_users_email"),
        "safe mode hides row trash"
    );
    press(&mut rt, "idx-delete-confirm");
    assert!(
        !all_actions(&rt)
            .iter()
            .any(|a| matches!(a, IndexesAction::DropIndex)),
        "safe mode leaves the confirm inert"
    );
}

#[test]
fn create_dialog_requires_exact_driver_review_and_emits_typed_intent() {
    use datazen_sql::schema::{PlanStatement, StatementRisk, StructureCapabilities, StructureChangePlan};
    use datazen_ui_api::{NativeReviewedIndexPlan, NativeStructureTarget};
    let mut rt = runtime(scene(table_state(), true), DESIGN);
    rt.frame(0.0);
    press(&mut rt, "idx-new-index");
    assert!(has_key(&rt, CREATE_KEY), "the create dialog opens");
    assert_eq!(
        text_of(&rt, "idx-create-title"),
        t("common.newIndex"),
        "the create title uses common.newIndex"
    );
    // The worker supplies the real driver's capabilities; this isolated unit
    // fixture never executes SQL. Host / PG integration covers actual planning.
    rt.state.vm.accept_capabilities(StructureCapabilities {
        create_index: true,
        index_type: true,
        index_methods: vec!["btree".into(), "hash".into(), "gin".into(), "gist".into()],
        ..Default::default()
    });
    rt.invalidate();
    rt.frame(0.0);
    press(&mut rt, "idx-col-toggle-email");
    assert!(rt.state.vm.selected_cols.iter().any(|c| c == "email"));
    press(&mut rt, "idx-unique-toggle");
    assert!(rt.state.vm.is_unique);
    press(&mut rt, "idx-method-trigger");
    press(&mut rt, "option2");
    assert_eq!(rt.state.vm.index_type, "gin", "the driver-provided method is selected");
    assert!(!has_key(&rt, "idx-sql-text"), "no locally fabricated preview");
    let draft = rt.state.vm.ready_draft("users").unwrap();
    let sql = r#"CREATE UNIQUE INDEX "idx_users_email" ON "public"."users" USING gin ("email")"#;
    rt.state.vm.reviewed = Some(NativeReviewedIndexPlan {
        target: NativeStructureTarget {
            connection: "test".into(), session: 1, database: "app_db".into(),
            schema: "public".into(), table: "users".into(),
        },
        revision: 2,
        change: draft,
        proof: "isolated-test-receipt".into(),
        plan: StructureChangePlan {
            statements: vec![PlanStatement { sql: sql.into(), summary: "Create index".into(), risk: StatementRisk::Additive }],
            warnings: vec!["driver advisory".into()],
        },
    });
    rt.invalidate();
    rt.frame(0.0);
    assert_eq!(text_of(&rt, "idx-sql-text"), sql, "display the actual delivered qualified plan");
    assert_eq!(text_of(&rt, "idx-sql-warning-0"), "driver advisory");
    assert_eq!(text_of(&rt, "idx-col-order-email"), "#1");

    // An edited draft must hide the stale review and cannot submit it.
    let worker_fixture = rt.state.vm.reviewed.clone().unwrap();
    press(&mut rt, "idx-unique-toggle");
    assert!(!has_key(&rt, "idx-sql-text"));
    let action_count = all_actions(&rt).iter().filter(|a| matches!(a, IndexesAction::CreateIndex)).count();
    if let Some((x,y)) = rt.find("idx-create-submit") {
        rt.pointer_down(x,y); rt.pointer_up(x,y); settle(&mut rt);
    }
    assert_eq!(all_actions(&rt).iter().filter(|a| matches!(a, IndexesAction::CreateIndex)).count(), action_count);
    press(&mut rt, "idx-unique-toggle");
    assert!(!has_key(&rt, "idx-sql-text"), "reverting the field needs a real new reply");
    rt.state.vm.reviewed = Some(worker_fixture);
    rt.invalidate();
    rt.frame(0.0);
    assert_eq!(text_of(&rt, "idx-sql-text"), sql);
    press(&mut rt, "idx-create-submit");
    assert!(all_actions(&rt).iter().any(|action| matches!(action, IndexesAction::CreateIndex)));
}

#[test]
fn empty_loading_and_error_branches_pin_their_keys() {
    let mut rt = runtime(scene(IndexesViewState::default(), true), MIN);
    rt.frame(0.0);
    assert!(
        has_key(&rt, EMPTY_KEY),
        "an empty index list shows the empty state"
    );
    assert_eq!(
        text_of(&rt, "idx-empty-text"),
        t("indexes.noIndexes"),
        "the empty line uses indexes.noIndexes"
    );
    assert!(
        has_key(&rt, "idx-edit-in-structure-empty"),
        "the empty edit button is kept"
    );
    assert!(
        has_key(&rt, "idx-create-first"),
        "the empty create button is kept"
    );
    press(&mut rt, "idx-create-first");
    assert!(
        has_key(&rt, CREATE_KEY),
        "create-first opens the dialog too"
    );

    let mut loading = IndexesViewState::default();
    loading.loading = true;
    let rt = runtime(scene(loading, false), MIN);
    assert!(
        has_key(&rt, LOADING_KEY),
        "the loading branch shows the spinner state"
    );
    assert_eq!(text_of(&rt, "idx-loading-text"), t("indexes.loading"));

    let mut error = IndexesViewState::default();
    error.error = "disk gone".to_owned();
    let mut rt = runtime(scene(error, false), MIN);
    rt.frame(0.0);
    assert!(
        has_key(&rt, ERROR_KEY),
        "the error branch shows the copyable error"
    );
    assert!(
        has_key(&rt, "idx-error-text"),
        "the error message node is composed"
    );
    press(&mut rt, "idx-retry");
    assert!(
        all_actions(&rt).contains(&IndexesAction::Retry),
        "retry asks the host to reload"
    );
}

#[test]
fn the_edit_structure_port_navigates_with_the_table_name() {
    let mut rt = runtime(scene(table_state(), true), DESIGN);
    rt.frame(0.0);
    press(&mut rt, "idx-edit-in-structure");
    let navigated = rt.state.navigated.borrow().clone();
    assert_eq!(
        navigated,
        vec!["users".to_owned()],
        "edit-in-structure forwards tableName"
    );
}

#[test]
fn geometry_stays_inside_both_windows_in_both_themes() {
    for (width, height) in [MIN, DESIGN] {
        for dark in [true, false] {
            let mut state = table_state();
            state.indexes.extend(
                (0..8).map(|i| index(&format!("idx_extra_{i}"), &["id"], false, false, None)),
            );
            let mut rt = runtime(scene(state, dark), (width, height));
            rt.frame(0.0);
            // Check the table first, then the create and delete overlays.
            for phase in 0..3 {
                if phase == 1 {
                    press(&mut rt, "idx-new-index");
                } else if phase == 2 {
                    press(&mut rt, "idx-create-cancel");
                    press(&mut rt, "idx-delete-index-idx_users_email");
                }
                for element in rt.elements().into_iter().filter(|e| !e.exiting) {
                    let [x, y, w, h] = element.rect;
                    assert!(
                        x >= -0.5 && x + w <= width + 0.5,
                        "{width}x{height} dark={dark} phase={phase}: {:?} {:?} overflows horizontally",
                        element.key,
                        element.rect
                    );
                    assert!(
                        y >= -0.5 && y + h <= height + 0.5,
                        "{width}x{height} dark={dark} phase={phase}: {:?} {:?} overflows vertically",
                        element.key,
                        element.rect
                    );
                }
            }
        }
    }
}

#[test]
fn no_host_port_keeps_the_view_read_only() {
    let mut scene = scene(table_state(), true);
    scene.no_port = true;
    let mut rt = runtime(scene, MIN);
    rt.frame(0.0);
    assert!(
        has_key(&rt, ROOT_KEY),
        "no-port composition still renders the table"
    );
    assert!(
        has_key(&rt, "idx-new-index"),
        "the new-index button is still shown"
    );
    let (x, y) = rt
        .find("idx-new-index")
        .unwrap_or_else(|| panic!("new-index button exists"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert!(
        !has_key(&rt, CREATE_KEY),
        "without a callback the button is inert"
    );
}
