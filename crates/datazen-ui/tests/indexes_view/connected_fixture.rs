//! Mount the actual workspace Indexes route and answer its own typed ports.
//! The test fixture supplies metadata and worker receipts, never paints an
//! alternative Indexes list or executes a database command.
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::mpsc::{self, Sender};

use datazen_ui::test_support::{
    view, AdapterDelivery, AdapterJob, AppState, Catalog, ConnectionProfile, DatabaseNode,
    DesktopAdapter, IndexSpec, NativeIndexChange, NativeIndexReview, NativeIndexReviewReply,
    NativeReviewedIndexPlan, NativeStructureTarget, NativeTablePage, NativeTableRowCount,
    SchemaNode, TablePage, TableStructure, TableView, WorkspaceApi,
};
use datazen_ui_api::ColumnSpec;
use rune::{ElementInfo, Env, Runtime};

pub const TABLE: &str = "users";
pub const MIN: (f32, f32) = (960.0, 640.0);
pub const DESIGN: (f32, f32) = (1440.0, 816.0);

pub fn target() -> NativeStructureTarget {
    NativeStructureTarget {
        connection: "local".into(),
        session: 7,
        database: "app_db".into(),
        schema: "public".into(),
        table: TABLE.into(),
    }
}

pub fn index(
    name: &str,
    columns: &[&str],
    unique: bool,
    primary: Option<bool>,
    kind: Option<&str>,
) -> IndexSpec {
    IndexSpec {
        name: name.into(),
        columns: columns.iter().map(|c| (*c).to_owned()).collect(),
        unique,
        primary,
        index_type: kind.map(str::to_owned),
    }
}

pub fn structure() -> TableStructure {
    TableStructure {
        columns: ["id", "email", "name"]
            .into_iter()
            .map(|name| ColumnSpec {
                name: name.into(),
                sql_type: if name == "id" { "integer" } else { "text" }.into(),
                nullable: name != "id",
            })
            .collect(),
        indexes: vec![
            index("users_pkey", &["id"], true, Some(true), Some("btree")),
            index("idx_users_email", &["email"], true, Some(false), None),
            index(
                "idx_users_name",
                &["name"],
                false,
                Some(false),
                Some("hash"),
            ),
            index("idx_unknown", &["name", "email"], false, None, None),
        ],
        ..Default::default()
    }
}

pub struct Review {
    pub target: NativeStructureTarget,
    pub change: Option<NativeIndexChange>,
    pub answer: Sender<Result<NativeIndexReview, String>>,
}

pub struct Submission {
    pub target: NativeStructureTarget,
    pub change: NativeIndexChange,
    pub reviewed: Option<NativeReviewedIndexPlan>,
    pub answer: Sender<Result<(), String>>,
}

#[derive(Default)]
pub struct Calls {
    pub jobs: RefCell<Vec<AdapterJob>>,
    pub reviews: RefCell<VecDeque<Review>>,
    pub submissions: RefCell<VecDeque<Submission>>,
    pub safe: Cell<bool>,
    pub supported: Cell<bool>,
}

struct Fixture(Rc<Calls>);
datazen_ui_api::default_desktop_ports!(Fixture, except SchemaPort, PreferencesPort);

impl datazen_ui_api::ports::ConnectionPort for Fixture {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(vec![])
    }
}
impl datazen_ui_api::ports::TablePort for Fixture {}
impl datazen_ui_api::ports::PreferencesPort for Fixture {
    fn read_native_safe_mode(&self) -> Result<bool, String> {
        Ok(self.0.safe.get())
    }
}
impl datazen_ui_api::ports::SchemaPort for Fixture {
    fn supports_native_index_change(&self, actual: &NativeStructureTarget) -> bool {
        self.0.supported.get() && actual == &target()
    }

    fn review_native_index(
        &mut self,
        target: NativeStructureTarget,
        change: Option<NativeIndexChange>,
    ) -> Result<NativeIndexReviewReply, String> {
        let (answer, receive) = mpsc::channel();
        self.0.reviews.borrow_mut().push_back(Review {
            target,
            change,
            answer,
        });
        Ok(receive)
    }

    fn start_native_index_change(
        &mut self,
        target: NativeStructureTarget,
        change: NativeIndexChange,
        reviewed: Option<NativeReviewedIndexPlan>,
    ) -> Result<mpsc::Receiver<Result<(), String>>, String> {
        let (answer, receive) = mpsc::channel();
        self.0.submissions.borrow_mut().push_back(Submission {
            target,
            change,
            reviewed,
            answer,
        });
        Ok(receive)
    }
}

impl DesktopAdapter for Fixture {
    fn begin_job(&mut self, job: AdapterJob) -> bool {
        if matches!(
            job,
            AdapterJob::ReadTable { .. } | AdapterJob::ReadStructure { .. }
        ) {
            self.0.jobs.borrow_mut().push(job);
            true
        } else {
            false
        }
    }
}

pub struct Mounted {
    pub rt: Runtime<AppState>,
    pub calls: Rc<Calls>,
    now: f64,
}

impl Mounted {
    pub fn new(size: (f32, f32), dark: bool) -> Self {
        let calls = Rc::new(Calls::default());
        calls.supported.set(true);
        let mut state = AppState::default();
        state.workspace.connect("local").unwrap();
        state.desktop_connection = Some("local".into());
        state.desktop_connections = Some(vec![ConnectionProfile {
            id: "local".into(),
            name: "Synthetic index owner".into(),
            engine: "postgresql".into(),
            host: None,
        }]);
        state.desktop_catalog = Some(Catalog {
            databases: vec![DatabaseNode {
                name: "app_db".into(),
                schemas: vec![SchemaNode {
                    name: "public".into(),
                    tables: vec![TABLE.into()],
                    views: vec![],
                }],
            }],
        });
        state.navigator_value_search_session_generation = Some(7);
        state.desktop = Box::new(Fixture(calls.clone()));
        state
            .open_table_tab(TABLE)
            .expect("open the selected ordinary table");
        let (generation, page, page_size) = calls
            .jobs
            .borrow()
            .iter()
            .rev()
            .find_map(|job| match job {
                AdapterJob::ReadTable {
                    generation,
                    table,
                    page,
                    page_size,
                    ..
                } if table == TABLE => Some((*generation, *page, *page_size)),
                _ => None,
            })
            .expect("the live table requested its own page, not demo data");
        let mut rt = Runtime::new(
            state,
            view,
            size,
            Env {
                system_dark: dark,
                scale: 1.0,
            },
        );
        rt.update(|s, _| {
            s.deliver_host_job(AdapterDelivery::NativeTablePage {
                generation,
                page: Ok(NativeTablePage {
                    page: TablePage {
                        table: TABLE.into(),
                        columns: vec!["id".into(), "email".into(), "name".into()],
                        rows: vec![vec![
                            "1".into(),
                            "fixture@example.invalid".into(),
                            "Synthetic".into(),
                        ]],
                        page,
                        page_size,
                        total_rows: 1,
                        sort: None,
                        filter: None,
                        primary_key: vec!["id".into()],
                        read_only: Some("Synthetic read only page".into()),
                    },
                    applied_plan: None,
                    cell_copy_kinds: vec![],
                    primitive_identity_proven: false,
                    column_types: vec!["integer".into(), "text".into(), "text".into()],
                    row_count: NativeTableRowCount::Exact(1),
                    bounded_offset: false,
                }),
            })
        });
        rt.frame(0.0);
        assert!(rt.state.grid.has_page());
        assert_eq!(rt.state.grid.table_label(), TABLE);
        let mut mounted = Self {
            rt,
            calls,
            now: 0.0,
        };
        mounted.press("view-indexes");
        assert_eq!(mounted.rt.state.table_view, TableView::Indexes);
        mounted
    }

    pub fn loaded(size: (f32, f32), dark: bool, metadata: TableStructure) -> Self {
        let mut mounted = Self::new(size, dark);
        mounted.deliver(Ok(metadata));
        assert!(mounted.has("indexes-list"));
        mounted
    }

    pub fn generation(&self) -> u32 {
        let generation = self.rt.state.structures[TABLE].generation;
        assert!(self.calls.jobs.borrow().iter().any(|job| matches!(
            job, AdapterJob::ReadStructure { generation: actual, table } if *actual == generation && table == TABLE
        )));
        generation
    }

    pub fn deliver(&mut self, structure: Result<TableStructure, String>) {
        let generation = self.generation();
        self.deliver_generation(generation, structure);
    }

    pub fn deliver_generation(
        &mut self,
        generation: u32,
        structure: Result<TableStructure, String>,
    ) {
        self.rt.update(|s, _| {
            s.deliver_host_job(AdapterDelivery::StructureRead {
                generation,
                table: TABLE.into(),
                structure,
            })
        });
        self.rt.frame(0.0);
        self.rt.settle_all();
        self.rt.frame(0.0);
    }

    pub fn press(&mut self, key: &str) {
        self.rt.settle_all();
        self.rt.frame(0.0);
        let (x, y) = self
            .rt
            .find(key)
            .unwrap_or_else(|| panic!("missing actual control {key}"));
        self.rt.pointer_move(x, y);
        self.rt.frame(1.0 / 60.0);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.rt.settle_all();
        self.rt.frame(1.0 / 60.0);
    }

    pub fn poll(&mut self) {
        self.now += 1.0;
        let now = self.now;
        self.rt.update(|s, tx| {
            datazen_ui::app_poll(s, now, tx);
        });
        self.rt.settle_all();
        self.rt.frame(0.0);
    }

    pub fn has(&self, key: &str) -> bool {
        self.rt
            .elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(key) && !e.exiting)
    }

    pub fn element(&self, key: &str) -> ElementInfo {
        self.rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
            .unwrap_or_else(|| panic!("missing actual element {key}"))
    }

    pub fn texts_under(&self, key: &str) -> Vec<String> {
        self.rt
            .elements()
            .into_iter()
            .filter(|e| !e.exiting && e.path.split('/').any(|part| part == key))
            .filter_map(|e| e.text)
            .collect()
    }

    pub fn expect_text(&self, key: &str, expected: &str) {
        assert!(
            self.texts_under(key).iter().any(|text| text == expected),
            "{key} doesn't show {expected:?}: {:?}",
            self.texts_under(key)
        );
    }

    pub fn review(&self) -> Review {
        self.calls
            .reviews
            .borrow_mut()
            .pop_front()
            .expect("the actual dialog requests a typed review")
    }

    pub fn submitted(&self) -> Submission {
        self.calls
            .submissions
            .borrow_mut()
            .pop_front()
            .expect("explicit confirmation dispatches the exact typed change")
    }

    pub fn no_submit(&self) {
        assert!(
            self.calls.submissions.borrow().is_empty(),
            "review and cancellation cannot execute a change"
        );
    }

    pub fn set_safe(&mut self, safe: bool) {
        self.calls.safe.set(safe);
        self.rt.invalidate();
        self.rt.frame(0.0);
    }

    pub fn set_supported(&mut self, supported: bool) {
        self.calls.supported.set(supported);
        self.rt.invalidate();
        self.rt.frame(0.0);
    }
}
