use super::*;
use datazen_ui_api::{
    ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, NativeQueryDatabase,
    NativeQueryToolTarget, QueryDatabaseContext, TablePage,
};
use rune::{Env, Runtime};
use std::cell::RefCell;

struct Adapter;

datazen_ui_api::default_desktop_ports!(Adapter, except QueryPort);

impl datazen_ui_api::ports::ConnectionPort for Adapter {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}

impl datazen_ui_api::ports::QueryPort for Adapter {
    fn native_query_tool_target(&self) -> Option<NativeQueryToolTarget> {
        Some(NativeQueryToolTarget {
            live_generation: 42,
            current: NativeQueryDatabase {
                connection_id: "fixture".into(),
                database: "db".into(),
            },
            engine: "postgresql".into(),
            connection_read_only: false,
        })
    }

    fn native_query_database_context(&self) -> Option<QueryDatabaseContext> {
        Some(QueryDatabaseContext {
            current: self.native_query_tool_target().unwrap().current,
            choices: vec!["db".into(), "other".into()],
        })
    }
}

impl datazen_ui_api::ports::TablePort for Adapter {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        panic!("a query tool cannot read or execute through the editor effect")
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        panic!("a query tool cannot commit through the editor effect")
    }
}

impl DesktopAdapter for Adapter {}

#[derive(Debug, PartialEq, Eq)]
enum Event {
    Open(u32, String),
    Hidden(u32, String),
    Destroyed(u32),
    Reset(u64),
    Edit(QueryToolEditResult),
}

struct Provider(Rc<RefCell<Vec<Event>>>, TextEdit);

impl NativeQueryTool for Provider {
    fn entry_label(&self, scope: &QueryToolScope, _: BuiltinLanguage) -> Option<String> {
        (scope.engine == "postgresql").then(|| "Example query tool".to_owned())
    }

    fn open(&mut self, context: &QueryToolContext<'_>) -> Option<QueryToolRead> {
        self.0.borrow_mut().push(Event::Open(
            context.scope.tab_id,
            context.scope.database.clone(),
        ));
        None
    }

    fn hide(&mut self, scope: &QueryToolScope) {
        self.0
            .borrow_mut()
            .push(Event::Hidden(scope.tab_id, scope.database.clone()));
    }

    fn destroy_tab(&mut self, tab_id: u32, _: u64) {
        self.0.borrow_mut().push(Event::Destroyed(tab_id));
    }

    fn reset_session(&mut self, epoch: u64) {
        self.0.borrow_mut().push(Event::Reset(epoch));
    }

    fn render(
        &self,
        context: &QueryToolContext<'_>,
        _: Theme,
        _: bool,
        bind: &BindQueryToolAction<'_>,
        _bind_field: &BindQueryToolField<'_>,
    ) -> El {
        let action: QueryToolAction = Rc::new(context.editor_revision);
        bind(
            rune::row()
                .key("fixture-tool-apply")
                .h(32.0)
                .child(rune::text("Apply test edit")),
            action,
        )
    }

    fn field_mut(&mut self, field: QueryToolFieldId) -> Option<&mut TextEdit> {
        (field == QueryToolFieldId(7)).then_some(&mut self.1)
    }

    fn action(&mut self, _: &QueryToolContext<'_>, action: QueryToolAction) -> QueryToolEffect {
        QueryToolEffect::Edit {
            expected_revision: *action.downcast::<u64>().expect("provider's own revision"),
            edit: QueryToolEdit::AppendConfirmed("SELECT 11;".into()),
        }
    }

    fn edit_finished(&mut self, result: QueryToolEditResult) -> bool {
        self.0.borrow_mut().push(Event::Edit(result));
        true
    }
}

fn fixture(with_provider: bool) -> (AppState, Rc<RefCell<Vec<Event>>>) {
    let mut state = AppState::default();
    state.active = Section::Workspace;
    state.desktop = Box::new(Adapter);
    state.connection.desktop_connection = Some("fixture".into());
    state.open_query_tab("Test query").unwrap();
    state.query.active_editor.sql = crate::sql_editor::SqlEditor::from_doc("SELECT 7;");
    let events = Rc::new(RefCell::new(Vec::new()));
    if with_provider {
        state.query.query_tool.provider = Some(Box::new(Provider(events.clone(), TextEdit::default())));
    }
    (state, events)
}

fn click(rt: &mut Runtime<AppState>, key: &str, time: f64) {
    let (x, y) = rt.find(key).expect(key);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(time);
    rt.pointer_up(x, y);
    rt.frame(time + 0.08);
    rt.frame(time + 0.75);
}

#[test]
fn query_workspace_mount_is_opt_in_and_edit_is_undoable_without_execution() {
    let (off, _) = fixture(false);
    let mut rt = Runtime::new(off, crate::app::view, (1300., 800.), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(rt.find("query-tool-toggle").is_none());
    assert!(rt.find("sql-editor").is_some());

    let (on, events) = fixture(true);
    let generation = on.query.query_generation;
    let mut rt = Runtime::new(on, crate::app::view, (1300., 800.), Env::new(true, 1.0));
    rt.frame(0.0);
    click(&mut rt, "query-tool-toggle", 1.0);
    assert!(rt.find("sql-editor").is_none());
    click(&mut rt, "fixture-tool-apply", 2.0);
    assert!(rt.find("sql-editor").is_some());
    assert!(rt.state.query.active_editor.sql.focused());
    assert!(crate::test_support::query_editor_has_focus(&rt));
    assert_eq!(rt.state.query.active_editor.sql.doc(), "SELECT 7;\nSELECT 11;");
    assert_eq!(rt.state.query.query_generation, generation);
    assert!(rt.state.query.query_loading.is_none());

    rt.key(rune::KeyEvent {
        key: rune::Key::Text("x".into()),
        mods: Default::default(),
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.query.active_editor.sql.doc(), "SELECT 7;\nSELECT 11;x");
    assert!(rt.state.query.active_editor.sql.undo());
    assert_eq!(rt.state.query.active_editor.sql.doc(), "SELECT 7;\nSELECT 11;");
    assert!(rt.state.query.active_editor.sql.undo());
    assert_eq!(rt.state.query.active_editor.sql.doc(), "SELECT 7;");
    assert!(matches!(
        events.borrow().as_slice(),
        [
            Event::Open(..),
            Event::Edit(QueryToolEditResult::Applied { .. }),
            Event::Hidden(..)
        ]
    ));
}

#[test]
fn stale_field_binding_can_not_edit_the_new_mount_or_the_sql_editor() {
    let (mut state, _) = fixture(true);
    let initial = state.query_tool_entry().unwrap().0;
    state.toggle_query_tool(&initial);
    let first = state.current_mount().unwrap().token;
    state
        .query_tool_field_mut(first, QueryToolFieldId(7))
        .replace_text("first");

    state.choose_query_database(initial.tab_id, "other", &mut rune::Tx::default());
    let next = state.query_tool_entry().unwrap().0;
    state.toggle_query_tool(&next);
    let second = state.current_mount().unwrap().token;
    assert_ne!(first, second);
    let expected_revision = state.query.active_editor.sql.query_document_stamp().1;
    state
        .query_tool_field_mut(second, QueryToolFieldId(7))
        .replace_text("next");
    state
        .query_tool_field_mut(first, QueryToolFieldId(7))
        .replace_text("stale");
    state
        .query_tool_field_mut(second, QueryToolFieldId(999))
        .replace_text("absent");

    assert_eq!(
        state.query_tool_field_mut(second, QueryToolFieldId(7)).text,
        "next"
    );
    assert_eq!(state.query.active_editor.sql.doc(), "SELECT 7;");
    assert_eq!(state.query.active_editor.sql.query_document_stamp().1, expected_revision);
}

#[test]
fn old_mounts_and_editor_aba_cannot_apply() {
    let (mut state, events) = fixture(true);
    let (first, _) = state.query_tool_entry().unwrap();
    state.toggle_query_tool(&first);
    let initial = state.current_mount().unwrap().clone();
    let stale_revision = state.query.active_editor.sql.query_document_stamp().1;
    state.query.active_editor.sql.push_history();
    state.query.active_editor.sql.replace_range(0, 0, "x");
    assert!(state.query.active_editor.sql.undo());
    state.dispatch_query_tool(initial.token, Rc::new(stale_revision));
    assert_eq!(state.query.active_editor.sql.doc(), "SELECT 7;");
    assert!(state.query_tool_mounted());
    assert_eq!(
        events.borrow().last(),
        Some(&Event::Edit(QueryToolEditResult::Rejected))
    );

    state.query.query_database_targets.insert(
        first.tab_id,
        NativeQueryDatabase {
            connection_id: first.connection_id.clone(),
            database: "other".into(),
        },
    );
    state.sync_query_tool_target();
    assert!(!state.query_tool_mounted());
    state.toggle_query_tool(&first);
    assert!(!state.query_tool_mounted());
    let (other, _) = state.query_tool_entry().unwrap();
    state.toggle_query_tool(&other);
    state.dispatch_query_tool(initial.token, Rc::new(state.query.active_editor.sql.query_document_stamp().1));
    assert_eq!(state.query.active_editor.sql.doc(), "SELECT 7;");

    let second = state.open_query_tab("Second").unwrap();
    assert!(!state.query_tool_mounted());
    assert!(state.close_tab(second));
    assert!(events.borrow().contains(&Event::Destroyed(second)));
    state.disconnect();
    assert!(events.borrow().contains(&Event::Reset(first.session_epoch)));
    assert!(state.query_tool_entry().is_none());
}

#[path = "query_tool_continuation_tests.rs"]
mod continuation;

#[path = "query_tool_graph_tests.rs"]
mod graph;
