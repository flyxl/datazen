
use crate::data_grid::DataGrid;
use crate::state_def::AppState;
use crate::types::{Section, TableView};
use datazen_ui_api::{ColumnFilter, ColumnSort, TabKind};
use rune::TextEdit;

#[cfg(test)]
use datazen_ui_api::{
    AdapterDelivery, AdapterJob, Catalog, ConnectionProfile, DesktopAdapter, TablePage,
    WorkspaceApi,
};

pub(crate) mod bound_read;
pub(crate) mod catalog_deferred;
mod catalog_requests;
mod connection_change;
mod delivery;
mod query_database_target;
#[cfg(test)]
mod query_delivery_tests;
mod query_error_chat;
pub(crate) mod query_error_diagnosis;
mod query_error_display;
pub(crate) mod query_error_retry;
mod query_execution;
mod query_results;
pub(crate) mod table_drafts;
mod table_pages;
pub(crate) mod time_display;

pub(crate) struct TableNextProbe {
    generation: u32,
    tab_id: u32,
    connection: Option<String>,
    table: String,
    from: u32,
    page_size: u32,
    sort: Option<ColumnSort>,
    filter: Option<ColumnFilter>,
    exhausted: bool,
}

impl TableNextProbe {
    fn still_scoped(&self, state: &AppState) -> bool {
        self.generation == state.table.read_generation
            && self.connection == state.connection.desktop_connection
            && state.connection.connect_loading.is_none()
            && state.table.active.grid.has_page()
            && state.table.active.grid.table_label() == self.table
            && state.table.active.grid.page() == self.from
            && state.table.active.grid.page_size() == self.page_size
            && state.effective_table_page_size(&self.table) == self.page_size
            && state.tabs.selected().is_some_and(|tab| {
                tab.kind == TabKind::Table && tab.id == self.tab_id && tab.title == self.table
            })
            && state.manual_sort_for_table(&self.table) == self.sort.as_ref()
            && state.table.active.filter == self.filter
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TablePageSizeOwner {
    tab: u32,
    connection: String,
    session: u32,
    database: String,
    schema: String,
    table: String,
}

pub(crate) struct ConnectedFkActions {
    request: datazen_ui_api::NativeForeignKeyActionsRequest,
    tab: u32,
    rows: Option<Vec<datazen_ui_api::NativeForeignKeyActions>>,
}

impl ConnectedFkActions {
    fn matches(&self, request: &datazen_ui_api::NativeForeignKeyActionsRequest, tab: u32) -> bool {
        self.tab == tab && self.request == *request
    }
}

fn paired_fk_actions(
    keys: &[datazen_ui_api::ForeignKeySpec],
    actions: &[datazen_ui_api::NativeForeignKeyActions],
) -> bool {
    let mut unique = std::collections::HashSet::new();
    keys.len() == actions.len()
        && keys.iter().zip(actions).all(|(key, action)| {
            key == &action.key
                && unique.insert((
                    key.name.as_str(),
                    key.columns.as_slice(),
                    key.target_table.as_str(),
                    key.target_columns.as_slice(),
                ))
        })
}

impl AppState {
    pub fn next_read_generation(&mut self) -> u32 {
        let generation = self
            .next_available_table_read_generation()
            .expect("Native table read generation exhausted");
        self.start_table_read_generation(generation);
        generation
    }

    fn start_table_read_generation(&mut self, generation: u32) {
        self.clear_time_display_read();
        self.table.table_page_size_picker = None;
        self.table.table_page_size_read = None;
        self.table.table_page_size_retry = None;
        self.table.table_page_size_offer = None;
        self.table.table_detail.dismiss();
        self.table.table_freeze.dismiss();
        self.table.table_field_filter.dismiss();
        self.table.table_next_probe = None;
        self.table.read_generation = generation;
    }

    pub fn sync_grid_to_selected_tab(&mut self) {
        self.hub.visit(self.tabs.selected().map(|tab| tab.id));
        self.park_table_draft();
        self.retire_table_time_display_route();
        self.table.table_page_size_picker = None;
        self.table.table_page_size_retry = None;
        if let Some((owner, read, _)) = self.table.table_page_size_read.as_ref() {
            if self.tabs.selected().map(|selected| selected.id) != Some(owner.tab) {
                let read = *read;
                self.next_read_generation();
                if self.table.table_loading == Some(read) {
                    self.table.table_loading = None;
                }
            }
        }
        self.schema.connected_fk_actions = None;
        self.schema.bound_structure = None;
        self.table.active.bound_table = None;
        if self.selected_bound_table().is_some()
            && !self
                .table.table_view
                .supported_by_bound_table(self.selected_bound_view())
        {
            self.table.table_view = crate::types::TableView::Data;
        }
        if self.table.table_loading.take().is_some() {
            self.next_read_generation();
        }
        self.table.table_read_error = None;
        self.table.active.grid = DataGrid::new();
        self.table.active.grid.set_editable(false);
        self.table.table_detail.dismiss();
        self.table.table_freeze.dismiss();
        self.table.table_field_filter.dismiss();
        if self.query.active_editor.results.find.owner.is_some() && !self.native_result_find_open() {
            self.query.active_editor.results.reset_find();
        }
        self.sync_query_editor_to_selected_tab();
        self.query.active_editor.sql.clear_catalog_completion();
        self.active = Section::Workspace;
        self.sync_er_to_selected_tab();
        self.table.active.table_page = 0;
        self.table.active.filter = None;
        self.clear_structured_filters();
        self.table.active.filter_column = 0;
        self.table.active.filter_editor = TextEdit::new(String::new());
        let selected = self
            .tabs
            .selected()
            .map(|tab| (tab.kind, tab.title.clone()));
        match selected {
            Some((TabKind::Table, title)) => {
                if self.selected_bound_table().is_some() {
                    self.begin_structure_read(&title);
                }
                if !self.restore_table_draft() {
                    self.show_table(&title);
                }
            }
            Some((TabKind::Query | TabKind::Object, _)) | None => {}
        }
    }
    pub fn close_tab(&mut self, id: u32) -> bool {
        if self.maybe_confirm_tab_close(id, None) {
            return false;
        }
        self.close_tab_now(id)
    }

    pub(crate) fn close_tab_with_return_focus(&mut self, id: u32, opener: String) {
        if !self.maybe_confirm_tab_close(id, Some(opener)) {
            self.close_tab_now(id);
        }
    }

    pub(crate) fn close_tab_now(&mut self, id: u32) -> bool {
        if self.database_er_tab_id() == Some(id) {
            return self.close_database_er_tab(id);
        }
        let previous = self.tabs.selected().map(|tab| tab.id);
        let was_query = self
            .tabs
            .get(id)
            .is_some_and(|tab| tab.kind == TabKind::Query);
        self.record_closed_tab(id);
        if !self.tabs.close(id) {
            return false;
        }
        if self.connection.create_table.tab == Some(id) {
            self.connection.create_table = Default::default();
        }
        crate::views::navigator::native_objects::close_tab(self, id);
        crate::views::navigator::native_monitor::close_tab(self, id);
        self.table.forget_tab(id);
        self.schema.er_open_menu.forget_tab(id);
        self.discard_query_editor_tab(id);
        self.query.query_database_targets.remove(&id);
        if was_query {
            self.query_tool_destroyed_tab(id);
        }
        self.desktop.retire_native_query_transaction(id);
        if self
            .query.query_plan
            .as_ref()
            .is_some_and(|plan| plan.tab_id == id)
        {
            self.query.query_plan = None;
        }
        if self.query.query_database_picker_tab == Some(id) {
            self.query.query_database_picker_tab = None;
        }
        if self.tabs.selected().map(|tab| tab.id) != previous {
            self.sync_grid_to_selected_tab();
        }
        true
    }
}

#[cfg(test)]
mod bound_structure_tests {
    use super::*;
    use datazen_ui_api::{
        Catalog, DatabaseNode, NativeStructureTarget, SchemaNode, TableStructure,
    };

    #[test]
    fn old_loading_or_error_is_discarded_when_a_tab_changes() {
        let mut state = AppState::default();
        state.workspace.connect("local").unwrap();
        let table = state.open_table_tab("customers").unwrap();
        assert!(state.table.active.grid.has_page());
        let old_read = state.table.read_generation;

        state.table.table_loading = Some(old_read);
        state.table.table_read_error = Some("Old table error".into());
        state.open_query_tab("Independent query").unwrap();
        assert!(state.table.table_loading.is_none());
        assert!(state.table.table_read_error.is_none());
        assert!(!state.table.active.grid.has_page());

        state.deliver_host_job(AdapterDelivery::TablePage {
            generation: old_read,
            page: Err("Late table failure".into()),
        });
        assert!(state.table.table_read_error.is_none());
        assert!(!state.table.active.grid.has_page());

        assert!(state.select_tab(table));
        assert!(state.table.active.grid.has_page());
        assert_eq!(state.table.active.grid.table_label(), "customers");
    }

    #[test]
    fn bound_tab_reload_and_structure_never_fall_back_to_bare_jobs() {
        use datazen_ui_api::{
            ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, TablePage,
        };
        use std::{cell::RefCell, rc::Rc};

        struct Capture(Rc<RefCell<Vec<AdapterJob>>>);
        datazen_ui_api::default_desktop_ports!(Capture);

        impl datazen_ui_api::ports::ConnectionPort for Capture {
            fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
                Ok(vec![])
            }
        }

        impl datazen_ui_api::ports::TablePort for Capture {
            fn read_table_page(
                &mut self,
                _: &str,
                _: u32,
                _: u32,
                _: Option<&ColumnSort>,
                _: Option<&ColumnFilter>,
            ) -> Result<TablePage, String> {
                panic!("bound tab attempted bare synchronous read")
            }

            fn commit_cells(
                &mut self,
                _: &str,
                _: &[(u32, String, String)],
            ) -> Result<u32, String> {
                panic!("fixture is read only")
            }
        }

        impl DesktopAdapter for Capture {
            fn begin_job(&mut self, job: AdapterJob) -> bool {
                assert!(matches!(
                    &job,
                    AdapterJob::ReadBoundTable { .. } | AdapterJob::ReadBoundStructure { .. }
                ));
                self.0.borrow_mut().push(job);
                true
            }
        }

        let mut state = AppState::default();
        let capture = Rc::new(RefCell::new(Vec::new()));
        state.desktop = Box::new(Capture(capture.clone()));
        state.active = Section::Workspace;
        state.connection.desktop_connection = Some("real".into());
        state.connection.navigator_value_search_session_generation = Some(11);
        state.connection.desktop_catalog = Some(Catalog {
            databases: vec![DatabaseNode {
                name: "fixture".into(),
                schemas: vec![SchemaNode {
                    name: "fixture".into(),
                    tables: vec!["shared".into()],
                    views: vec![],
                }],
            }],
        });
        let target = NativeStructureTarget {
            connection: "real".into(),
            session: 11,
            database: "fixture".into(),
            schema: "fixture".into(),
            table: "shared".into(),
        };
        let id = state.open_bound_table_tab(target.clone()).unwrap();
        assert_eq!(state.tabs.selected().unwrap().id, id);
        state.table.active.table_page = 2;
        state.table.active.filter = Some(ColumnFilter {
            column: "note".into(),
            contains: "synthetic".into(),
        });
        state.reload_table_page();
        let jobs = capture.borrow();
        assert!(
            matches!(&jobs[0], AdapterJob::ReadBoundStructure { target: owner, .. } if owner == &target)
        );
        assert!(
            matches!(&jobs[1], AdapterJob::ReadBoundTable { target: owner, page: 0, .. } if owner == &target)
        );
        assert!(
            matches!(&jobs[2], AdapterJob::ReadBoundTable { target: owner, page: 2, filter: Some(filter), .. }
            if owner == &target && filter.contains == "synthetic")
        );
        drop(jobs);
        state.connection.navigator_value_search_session_generation = Some(12);
        state.reload_table_page();
        assert_eq!(capture.borrow().len(), 3);
        assert!(!state.table.active.grid.is_editable());
        assert!(state.table.table_read_error.is_some());
    }

    #[test]
    fn bound_delivery_keeps_only_the_latest_selected_session() {
        let mut state = AppState::default();
        state.active = Section::Workspace;
        state.connection.desktop_connection = Some("second".into());
        state.connection.navigator_value_search_session_generation = Some(2);
        state.connection.desktop_catalog = Some(Catalog {
            databases: vec![DatabaseNode {
                name: "fixture".into(),
                schemas: vec![SchemaNode {
                    name: "fixture".into(),
                    tables: vec!["shared".into()],
                    views: vec![],
                }],
            }],
        });
        let tab = state.tabs.open(TabKind::Table, "shared").unwrap();
        let target = NativeStructureTarget {
            connection: "second".into(),
            session: 2,
            database: "fixture".into(),
            schema: "fixture".into(),
            table: "shared".into(),
        };
        let old = NativeStructureTarget {
            connection: "first".into(),
            session: 1,
            ..target.clone()
        };
        state.table.bound_table_tabs.insert(tab, target.clone());
        state.schema.bound_structure = Some((8, target.clone(), None));
        let delivery = |generation, target, sql: &str| AdapterDelivery::BoundStructure {
            generation,
            target,
            result: Ok(TableStructure {
                ddl: sql.into(),
                ..Default::default()
            }),
        };
        state.deliver_host_job(delivery(8, old, "wrong connection"));
        state.deliver_host_job(delivery(7, target.clone(), "wrong generation"));
        let retired_same_profile = NativeStructureTarget { session: 1, ..target.clone() };
        state.deliver_host_job(delivery(8, retired_same_profile, "retired same profile"));
        assert!(state.schema.bound_structure.as_ref().unwrap().2.is_none());
        state.deliver_host_job(delivery(8, target.clone(), "exact"));
        state.deliver_host_job(delivery(8, target, "duplicate"));
        assert_eq!(
            state.schema.bound_structure.unwrap().2.unwrap().unwrap().ddl,
            "exact"
        );
        assert!(state.schema.structures.is_empty());
    }
}

#[cfg(test)]
mod ordinary_data_page_size_tests {
    use super::*;
    use datazen_ui_api::{DatabaseNode, SchemaNode};
    use std::{cell::RefCell, rc::Rc};

    #[test]
    fn owns_only_exact_tab_session_and_drops_old_a_delivery_when_b_opens() {
        struct Capture(Rc<RefCell<Vec<AdapterJob>>>);
        datazen_ui_api::default_desktop_ports!(Capture);

        impl datazen_ui_api::ports::ConnectionPort for Capture {
            fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
                Ok(vec![])
            }
        }

        impl datazen_ui_api::ports::TablePort for Capture {
            fn read_table_page(
                &mut self,
                _: &str,
                _: u32,
                _: u32,
                _: Option<&ColumnSort>,
                _: Option<&ColumnFilter>,
            ) -> Result<TablePage, String> {
                panic!("expected queued read")
            }

            fn commit_cells(
                &mut self,
                _: &str,
                _: &[(u32, String, String)],
            ) -> Result<u32, String> {
                panic!("no mutations")
            }
        }

        impl DesktopAdapter for Capture {
            fn begin_job(&mut self, job: AdapterJob) -> bool {
                self.0.borrow_mut().push(job);
                true
            }
        }
        let mut state = AppState::default();
        let jobs = Rc::new(RefCell::new(Vec::new()));
        state.desktop = Box::new(Capture(jobs.clone()));
        state.active = Section::Workspace;
        state.connection.desktop_connection = Some("test".into());
        state.connection.navigator_value_search_session_generation = Some(7);
        state.connection.desktop_catalog = Some(Catalog {
            databases: vec![DatabaseNode {
                name: "main".into(),
                schemas: vec![SchemaNode {
                    name: "main".into(),
                    tables: vec!["a".into(), "b".into()],
                    views: vec![],
                }],
            }],
        });
        let a = state.tabs.open(TabKind::Table, "a").unwrap();
        state.table.table_view = TableView::Data;
        let default = state.table_page_size();
        let size = if default == 50 { 100 } else { 50 };
        state.table.active.table_page = 1;
        state.table.active.grid.load_page(&TablePage {
            table: "a".into(),
            columns: vec!["id".into()],
            rows: vec![vec!["42".into()]],
            page: 1,
            page_size: default,
            total_rows: 200,
            sort: None,
            filter: None,
            primary_key: vec![],
            read_only: Some("fixture".into()),
        });
        state.table.active.filter = Some(ColumnFilter {
            column: "id".into(),
            contains: "4".into(),
        });
        let read = state.table.read_generation;
        state.choose_table_page_size(a, 6, read, size);
        assert!(jobs.borrow().is_empty());
        state.choose_table_page_size(a, 7, read, size);
        let old = state.table.read_generation;
        assert_eq!(state.table.active.table_page, 0);
        assert_eq!(state.table_page_size(), default);
        assert!(
            matches!(&jobs.borrow()[0], AdapterJob::ReadTable { table, page: 0, page_size,
            filter: Some(filter), .. } if table == "a" && *page_size == size && filter.contains == "4")
        );
        assert!(!state.table.active.grid.is_editable());
        assert!(state.table_page_size_retry_owner().is_none());
        state.deliver_table_page(old, Err("temporary fixture read failure".into()));
        let (retry, retry_read) = state.table_page_size_retry_owner().unwrap();
        state.retry_table_page_size(&retry, retry_read);
        let retry_in_flight = state.table.read_generation;
        assert!(
            matches!(&jobs.borrow()[1], AdapterJob::ReadTable { table, page: 0, page_size,
            filter: Some(filter), .. } if table == "a" && *page_size == size && filter.contains == "4")
        );
        state.tabs.open(TabKind::Table, "b").unwrap();
        state.sync_grid_to_selected_tab();
        assert!(matches!(&jobs.borrow()[2],
            AdapterJob::ReadTable { table, page_size, .. } if table == "b" && *page_size == default));
        state.deliver_table_page(retry_in_flight, Err("late a".into()));
        state.retry_table_page_size(&retry, retry_read);
        assert!(state.table.table_read_error.is_none());
        assert!(state.select_tab(a));
        assert_eq!(state.effective_table_page_size("a"), size);
        state.connection.desktop_catalog.as_mut().unwrap().databases[0].schemas[0].name = "renamed".into();
        assert_eq!(state.effective_table_page_size("a"), default);
        state.connection.desktop_catalog.as_mut().unwrap().databases[0].schemas[0].name = "main".into();
        state.connection.navigator_value_search_session_generation = Some(8);
        assert_eq!(state.effective_table_page_size("a"), default);
    }
}

#[cfg(test)]
mod connected_fk_actions_tests {
    use super::*;
    use datazen_ui_api::{
        native_navigator_objects::Attachment, Catalog, ColumnFilter, ColumnSort, ConnectionProfile,
        DatabaseNode, DesktopAdapter, ForeignKeySpec, NativeForeignKeyActions,
        NativeForeignKeyActionsRequest, SchemaNode, TablePage, TableStructure,
    };
    use std::{cell::RefCell, rc::Rc};

    type Receipt =
        Rc<RefCell<Option<(NativeForeignKeyActionsRequest, Vec<NativeForeignKeyActions>)>>>;

    struct Port {
        attachment: Rc<RefCell<Attachment>>,
        receipt: Receipt,
    }

    datazen_ui_api::default_desktop_ports!(Port);

    impl datazen_ui_api::ports::ConnectionPort for Port {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(vec![])
        }

        fn native_navigator_objects_attachment(&self) -> Option<Attachment> {
            Some(self.attachment.borrow().clone())
        }
    }

    impl datazen_ui_api::ports::TablePort for Port {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            panic!("unexpected read")
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("FK actions are read only")
        }

        fn take_native_foreign_key_actions(
            &mut self,
            expected: &NativeForeignKeyActionsRequest,
        ) -> Option<Vec<NativeForeignKeyActions>> {
            let (scope, actions) = self.receipt.borrow_mut().take()?;
            (scope == *expected).then_some(actions)
        }
    }

    impl DesktopAdapter for Port {
        fn begin_job(&mut self, job: AdapterJob) -> bool {
            assert!(matches!(job, AdapterJob::ReadStructure { .. }));
            true
        }
    }

    #[test]
    fn ordinary_generation_delivery_pairs_only_real_same_attachment_fk_actions() {
        let attachment = Rc::new(RefCell::new(Attachment {
            connection: "fixture".into(),
            generation: 4,
            attachment_token: "old".into(),
            engine: "sqlite".into(),
            quote_char: '"',
            default_database: Some("main".into()),
            object_kinds: vec![],
            object_databases: vec![],
            database_counts: false,
            relation_reads: true,
            batch_export: false,
            file_csv_import: false,
            server_status: false,
            process_list: false,
            terminate_process: false,
            privileges: false,
            grant_options: Vec::new(),
            revoke_table_privilege: false,
            drop_privilege_role: false,
            document_reads: false,
            document_writes: false,
        }));
        let receipt = Receipt::default();
        let mut state = AppState::default();
        state.desktop = Box::new(Port {
            attachment: attachment.clone(),
            receipt: receipt.clone(),
        });
        state.active = Section::Workspace;
        state.table.table_view = crate::types::TableView::ForeignKeys;
        state.connection.desktop_connection = Some("fixture".into());
        state.connection.navigator_value_search_session_generation = Some(4);
        state.connection.desktop_catalog = Some(Catalog {
            databases: vec![DatabaseNode {
                name: "main".into(),
                schemas: vec![SchemaNode {
                    name: "main".into(),
                    tables: vec!["child".into()],
                    views: vec![],
                }],
            }],
        });
        state.tabs.open(TabKind::Table, "child").unwrap();
        state.table.active.grid.load_page(&TablePage {
            table: "child".into(),
            columns: vec!["foo".into()],
            rows: vec![],
            page: 0,
            page_size: 25,
            total_rows: 0,
            sort: None,
            filter: None,
            primary_key: vec![],
            read_only: None,
        });
        let key = ForeignKeySpec {
            name: "relation".into(),
            columns: vec!["z".into(), "a".into()],
            target_table: "parent".into(),
            target_columns: vec!["b".into(), "c".into()],
        };
        let action = NativeForeignKeyActions {
            key: key.clone(),
            on_update: Some("CASCADE".into()),
            on_delete: Some("SET NULL".into()),
        };
        let deliver = |state: &mut AppState, generation| {
            state.deliver_host_job(AdapterDelivery::StructureRead {
                generation,
                table: "child".into(),
                structure: Ok(TableStructure {
                    foreign_keys: vec![key.clone()],
                    ..Default::default()
                }),
            })
        };
        state.begin_structure_read("child");
        let old = state.schema.connected_fk_actions.as_ref().unwrap().request.clone();
        state.begin_structure_read("child");
        let current = state.schema.connected_fk_actions.as_ref().unwrap().request.clone();
        assert_ne!(old.generation, current.generation);
        *receipt.borrow_mut() = Some((current.clone(), vec![action.clone()]));
        deliver(&mut state, current.generation);
        deliver(&mut state, old.generation);
        assert_eq!(
            state.connected_fk_actions_for("child").unwrap(),
            [action.clone()]
        );
        state.begin_structure_read("child");
        let missing = state
            .schema.connected_fk_actions
            .as_ref()
            .unwrap()
            .request
            .generation;
        deliver(&mut state, missing);
        assert!(state.connected_fk_actions_for("child").is_none());
        state.begin_structure_read("child");
        let old_token = state.schema.connected_fk_actions.as_ref().unwrap().request.clone();
        attachment.borrow_mut().attachment_token = "new".into();
        *receipt.borrow_mut() = Some((old_token.clone(), vec![action.clone()]));
        deliver(&mut state, old_token.generation);
        assert!(state.connected_fk_actions_for("child").is_none());
        let mut wrong = action.clone();
        wrong.key.target_columns.reverse();
        assert!(!paired_fk_actions(std::slice::from_ref(&key), &[wrong]));
        assert!(!paired_fk_actions(
            &[key.clone(), key],
            &[action.clone(), action]
        ));
        state.connection.desktop_catalog.as_mut().unwrap().databases[0]
            .schemas
            .push(SchemaNode {
                name: "conflicting".into(),
                tables: vec!["child".into()],
                views: vec![],
            });
        state.begin_structure_read("child");
        assert!(state.schema.connected_fk_actions.is_none());
    }
}
