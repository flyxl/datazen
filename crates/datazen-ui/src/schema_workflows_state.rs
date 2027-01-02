
use crate::state_def::AppState;
use crate::types::Section;
use crate::views::WorkflowFormSlots;
use datazen_ui_api::{
    ColumnDraft, DashboardWidget, TabKind, Workflow, WorkspaceApi, DESKTOP_NOT_IMPLEMENTED,
};
use rune::{TextEdit, Tx};

mod workflow_runs;
pub(crate) use workflow_runs::{workflow_run_fields, workflow_run_variables, WorkflowRunReply, WorkflowRuns};

#[derive(PartialEq, Eq)]
enum ErTabOwner {
    File(datazen_ui_api::native_sql_close::Owner),
    Navigator(datazen_ui_api::native_navigator_objects::Attachment),
}

pub(crate) struct ErDatabaseTab {
    id: u32,
    owner: ErTabOwner,
    scope: (String, String),
    opener: String,
    lease: std::rc::Rc<()>,
    mounted: bool,
    focus: Option<datazen_ui_api::native_er_catalog::Identity>,
}

fn er_close_neighbor(tabs: &[datazen_ui_api::Tab], id: u32) -> Option<u32> {
    let index = tabs.iter().position(|tab| tab.id == id)?;
    tabs.get(index + 1)
        .or_else(|| index.checked_sub(1).and_then(|left| tabs.get(left)))
        .map(|tab| tab.id)
}

pub(crate) const LEGACY_DASHBOARD_READ_FAILED: &str = "dashboard.legacyDashboardReadFailed";

fn legacy_dashboard_read_error(error: String) -> String {
    if error == DESKTOP_NOT_IMPLEMENTED {
        error
    } else {
        LEGACY_DASHBOARD_READ_FAILED.to_owned()
    }
}

impl AppState {
    pub fn host_workflows(&self) -> Result<Vec<Workflow>, String> {
        match self.desktop.workflows() {
            Err(error) if error == DESKTOP_NOT_IMPLEMENTED && self.demo_fallback_allowed() => {
                Ok(self.workspace.workflows())
            }
            read => read
                .map_err(|error| self.legacy_workflow_error(&error, "workflows.registryLoadFailed")),
        }
    }

    fn legacy_workflow_error(&self, error: &str, failure: &str) -> String {
        let key = if error == DESKTOP_NOT_IMPLEMENTED {
            "workflows.backendUnavailable"
        } else {
            failure
        };
        crate::i18n::translate_for_view(None, self.builtin_language(), key).to_owned()
    }

    pub(crate) fn read_legacy_dashboard_widgets(&self) -> Result<Vec<DashboardWidget>, String> {
        match self.desktop.dashboard_widgets() {
            Err(error) if error == DESKTOP_NOT_IMPLEMENTED && self.demo_fallback_allowed() => {
                Ok(self.workspace.dashboard_widgets())
            }
            readback => readback,
        }
        .map_err(legacy_dashboard_read_error)
    }

    pub fn host_widgets(&self) -> Vec<DashboardWidget> {
        self.read_legacy_dashboard_widgets().unwrap_or_default()
    }

    pub(crate) fn host_widget_bars(&self, id: u64) -> Result<Vec<(String, u32)>, String> {
        match self.desktop.widget_bars(id) {
            Err(error) if error == DESKTOP_NOT_IMPLEMENTED && self.demo_fallback_allowed() => {
                self.workspace.widget_bars(id)
            }
            readback => readback,
        }
        .map_err(legacy_dashboard_read_error)
    }

    pub fn structure_ddl(&self, table: &str) -> Result<String, String> {
        self.desktop
            .table_ddl(table)
            .or_else(|_| self.workspace.table_ddl(table))
    }
    pub fn structure_columns(
        &self,
        table: &str,
    ) -> Result<Vec<datazen_ui_api::ColumnSpec>, String> {
        self.desktop
            .table_columns(table)
            .or_else(|_| self.workspace.table_columns(table))
    }
    pub fn structure_indexes(&self, table: &str) -> Result<Vec<datazen_ui_api::IndexSpec>, String> {
        self.desktop
            .table_indexes(table)
            .or_else(|_| self.workspace.table_indexes(table))
    }
    pub fn structure_foreign_keys(
        &self,
        table: &str,
    ) -> Result<Vec<datazen_ui_api::ForeignKeySpec>, String> {
        self.desktop
            .table_foreign_keys(table)
            .or_else(|_| self.workspace.table_foreign_keys(table))
    }

    pub fn open_er(&mut self) {
        let catalog = self.catalog_view();
        let bound = self.selected_bound_table();
        let database = if let Some(owner) = bound {
            if !self.bound_structure_is_current(owner) {
                return;
            }
            catalog
                .databases
                .iter()
                .find(|db| db.name == owner.database)
        } else {
            catalog.databases.first()
        };
        let Some(database) = database else {
            return;
        };
        let schema = if let Some(owner) = bound {
            Some(owner.schema.clone())
        } else {
            let selected = self.tabs.selected().map(|tab| tab.title.clone());
            selected
                .and_then(|table| {
                    let mut matches = database
                        .schemas
                        .iter()
                        .filter(|schema| schema.tables.contains(&table));
                    let first = matches.next()?;
                    matches.next().is_none().then(|| first.name.clone())
                })
                .or_else(|| database.schemas.first().map(|schema| schema.name.clone()))
        };
        if let Some(schema) = schema {
            let database = database.name.clone();
            let existing = self
                .schema.er_database_tab
                .as_ref()
                .filter(|tab| {
                    tab.scope.0 == database
                        && tab.scope.1 == schema
                        && self.er_database_tab_current(tab)
                })
                .map(|tab| tab.id);
            if let Some(id) = existing {
                self.select_tab(id);
            } else {
                let _ = self.mount_er_schema(&database, &schema);
            }
        }
    }

    pub(crate) fn open_file_database_er_tab(
        &mut self,
        database: &str,
        owner: datazen_ui_api::native_sql_close::Owner,
        opener: String,
    ) -> Option<u32> {
        if database != self.active_file_catalog()?.name {
            return None;
        }
        self.open_navigator_er_tab(
            (database.to_owned(), database.to_owned()),
            ErTabOwner::File(owner),
            opener,
        )
    }

    pub(crate) fn navigator_schema_er_available(&self, database: &str, schema: &str) -> bool {
        self.desktop
            .native_navigator_objects_attachment()
            .is_some_and(|owner| {
                self.er_database_scope_current(
                    &ErTabOwner::Navigator(owner),
                    &(database.into(), schema.into()),
                )
            })
    }

    pub(crate) fn open_navigator_schema_er_tab(
        &mut self,
        database: String,
        schema: String,
        opener: String,
    ) -> Option<u32> {
        let owner = self.desktop.native_navigator_objects_attachment()?;
        self.open_navigator_er_tab((database, schema), ErTabOwner::Navigator(owner), opener)
    }

    fn open_navigator_er_tab(
        &mut self,
        scope: (String, String),
        owner: ErTabOwner,
        opener: String,
    ) -> Option<u32> {
        if self.active != Section::Workspace
            || self.connection.native_kv.is_some()
            || !self.er_database_scope_current(&owner, &scope)
        {
            return None;
        }
        let _ = self.retire_stale_database_row_er();
        if let Some(tab) = &self.schema.er_database_tab {
            let id = tab.id;
            if tab.scope == scope && tab.owner == owner {
                if let Some(tab) = &mut self.schema.er_database_tab {
                    tab.opener = opener;
                }
                return self.select_tab(id).then_some(id);
            }
            self.close_database_er_tab(id);
        }
        let title = crate::i18n::with_language(self.builtin_language(), || {
            crate::i18n::t("common.erDiagram").to_owned()
        });
        let id = self.tabs.open(TabKind::Object, &title)?;
        self.schema.er_database_tab = Some(ErDatabaseTab {
            id,
            owner,
            scope,
            opener,
            lease: std::rc::Rc::new(()),
            mounted: false,
            focus: None,
        });
        self.sync_grid_to_selected_tab();
        Some(id)
    }

    fn er_database_scope_current(&self, owner: &ErTabOwner, scope: &(String, String)) -> bool {
        if self.connection.connect_loading.is_some()
            || self.connection.native_kv.is_some()
            || self.query.sql_close_request.is_some()
        {
            return false;
        }
        let current_owner = match owner {
            ErTabOwner::File(owner) => {
                self.active_file_catalog()
                    .is_some_and(|file| scope.0 == file.name && scope.1 == file.name)
                    && self.connection.desktop_connection.as_ref() == Some(&owner.connection_id)
                    && self.connection.navigator_value_search_session_generation
                        == Some(owner.session_generation)
                    && self.desktop.native_sql_close_owner().as_ref() == Some(owner)
            }
            ErTabOwner::Navigator(owner) => {
                owner.relation_reads
                    && self.connection.desktop_connection.as_ref() == Some(&owner.connection)
                    && self.connection.navigator_value_search_session_generation == Some(owner.generation)
                    && self.desktop.native_navigator_objects_attachment().as_ref() == Some(owner)
                    && (owner.default_database.as_ref() == Some(&scope.0)
                        || owner.object_databases.contains(&scope.0))
            }
        };
        current_owner
            && self.connection.desktop_catalog.as_ref().is_some_and(|catalog| {
                let mut databases = catalog
                    .databases
                    .iter()
                    .filter(|database| database.name == scope.0);
                databases.next().is_some_and(|database| {
                    database
                        .schemas
                        .iter()
                        .filter(|schema| schema.name == scope.1)
                        .count()
                        == 1
                }) && databases.next().is_none()
            })
    }

    fn er_database_tab_current(&self, tab: &ErDatabaseTab) -> bool {
        self.tabs
            .get(tab.id)
            .is_some_and(|t| t.kind == TabKind::Object)
            && self.er_database_scope_current(&tab.owner, &tab.scope)
    }

    pub(crate) fn database_er_tab_id(&self) -> Option<u32> {
        self.schema.er_database_tab.as_ref().map(|tab| tab.id)
    }

    pub(crate) fn database_er_tab_connection(&self, id: u32) -> Option<&str> {
        let tab = self.schema.er_database_tab.as_ref().filter(|tab| tab.id == id)?;
        match &tab.owner {
            ErTabOwner::File(owner) => Some(owner.connection_id.as_str()),
            ErTabOwner::Navigator(owner) => Some(owner.connection.as_str()),
        }
    }

    pub(crate) fn database_er_tab_lease(&self, id: u32) -> Option<std::rc::Rc<()>> {
        self.schema.er_database_tab
            .as_ref()
            .filter(|tab| tab.id == id && self.er_database_tab_current(tab))
            .map(|tab| tab.lease.clone())
    }

    pub(crate) fn activate_database_er_tab(&mut self, id: u32, lease: &std::rc::Rc<()>) -> bool {
        self.active == Section::Workspace
            && self.connection.native_kv.is_none()
            && self
                .database_er_tab_lease(id)
                .is_some_and(|current| std::rc::Rc::ptr_eq(&current, lease))
            && self.select_tab(id)
    }

    pub(crate) fn sync_er_to_selected_tab(&mut self) {
        let target = self.schema.er_database_tab.as_ref().filter(|tab| {
            self.tabs
                .selected()
                .is_some_and(|selected| selected.id == tab.id)
                && self.er_database_tab_current(tab)
        });
        if let Some(tab) = target {
            if !tab.mounted {
                let scope = tab.scope.clone();
                let mounted = self.mount_er_schema(&scope.0, &scope.1);
                if let Some(tab) = self.schema.er_database_tab.as_mut() {
                    tab.mounted = mounted;
                }
            }
            return;
        }
        if let Some(tab) = self.schema.er_database_tab.as_mut() {
            tab.mounted = false;
        }
        self.schema.clear_er_view();
    }

    fn mount_er_schema(&mut self, database: &str, schema: &str) -> bool {
        let Some(tables) = self
            .catalog_view()
            .databases
            .iter()
            .find(|db| db.name == database)
            .and_then(|db| db.schemas.iter().find(|node| node.name == schema))
            .map(|node| node.tables.clone())
        else {
            return false;
        };
        self.schema.clear_er_view();
        self.schema.er_schema = Some((database.to_owned(), schema.to_owned()));
        self.schema.er_auto_fit_pending = !tables.is_empty();
        self.active = Section::Workspace;
        if !crate::views::er::metadata::begin(self, &tables) {
            for table in tables {
                self.begin_structure_read(&table);
            }
        }
        true
    }

    pub(crate) fn database_row_er_foreground(&self) -> bool {
        self.active == Section::Workspace
            && self.connection.native_kv.is_none()
            && self.schema.er_database_tab.as_ref().is_some_and(|tab| {
                tab.mounted
                    && self
                        .tabs
                        .selected()
                        .is_some_and(|selected| selected.id == tab.id)
                    && self.schema.er_schema.as_ref() == Some(&tab.scope)
                    && self.er_database_tab_current(tab)
            })
    }

    pub(crate) fn database_er_focus(&self) -> Option<&datazen_ui_api::native_er_catalog::Identity> {
        self.database_row_er_foreground()
            .then(|| self.schema.er_database_tab.as_ref()?.focus.as_ref())
            .flatten()
    }

    pub(crate) fn focus_database_er_table(
        &mut self,
        relation: datazen_ui_api::native_er_catalog::Identity,
    ) {
        if !self.database_row_er_foreground() {
            return;
        }
        let Some(tab) = self.schema.er_database_tab.as_mut() else {
            return;
        };
        if tab.focus.as_ref() != Some(&relation) {
            tab.focus = Some(relation);
            self.schema.er_graph_epoch = self.schema.er_graph_epoch.wrapping_add(1);
        }
    }

    pub(crate) fn visible_er_schema(&self) -> Option<&(String, String)> {
        if self.active != Section::Workspace || self.connection.native_kv.is_some() {
            return None;
        }
        if self.schema.er_database_tab.as_ref().is_some_and(|tab| {
            tab.mounted
                || self
                    .tabs
                    .selected()
                    .is_some_and(|selected| selected.id == tab.id)
        }) {
            return self
                .schema.er_schema
                .as_ref()
                .filter(|_| self.database_row_er_foreground());
        }
        self.schema.er_schema
            .as_ref()
            .filter(|_| !crate::views::query_selected(self))
    }

    pub(crate) fn retire_stale_database_row_er(&mut self) -> bool {
        let stale = self
            .schema.er_database_tab
            .as_ref()
            .filter(|tab| !self.er_database_tab_current(tab))
            .map(|tab| tab.id);
        stale.is_some_and(|id| self.close_database_er_tab(id))
    }

    pub(crate) fn close_database_er_tab(&mut self, id: u32) -> bool {
        let Some(tab) = self.schema.er_database_tab.take_if(|tab| tab.id == id) else {
            return false;
        };
        let active = self
            .tabs
            .selected()
            .is_some_and(|selected| selected.id == id);
        let next = active
            .then(|| er_close_neighbor(self.tabs.tabs(), id))
            .flatten();
        let removed = self.tabs.close(id);
        if tab.mounted {
            self.schema.clear_er_view();
        }
        if let Some(next) = next {
            self.tabs.select(next);
        }
        if active {
            self.sync_grid_to_selected_tab();
        }
        removed
    }

    pub(crate) fn close_er_tab_for_database(
        &mut self,
        connection_id: &str,
        database: &str,
    ) -> bool {
        let id = self.schema.er_database_tab.as_ref().and_then(|tab| {
            let owned = match &tab.owner {
                ErTabOwner::File(owner) => owner.connection_id == connection_id,
                ErTabOwner::Navigator(owner) => owner.connection == connection_id,
            };
            (owned && tab.scope.0 == database).then_some(tab.id)
        });
        id.is_some_and(|id| self.close_database_er_tab(id))
    }

    pub(crate) fn close_database_er_tab_with_focus(
        &mut self,
        id: u32,
        lease: &std::rc::Rc<()>,
        tx: &mut Tx,
    ) {
        let Some(tab) = self.schema.er_database_tab.as_ref().filter(|tab| {
            tab.id == id
                && std::rc::Rc::ptr_eq(&tab.lease, lease)
                && self.er_database_tab_current(tab)
        }) else {
            return;
        };
        if self.active != Section::Workspace || self.connection.native_kv.is_some() {
            return;
        }
        let opener = tab.opener.clone();
        if self.close_database_er_tab(id) {
            let key = self
                .tabs
                .selected()
                .map(|tab| format!("tab-{}", tab.id))
                .unwrap_or(opener);
            tx.focus(key, tx.by_keys());
        }
    }

    pub(crate) fn close_er_with_focus(&mut self, epoch: u64, _tx: &mut Tx) {
        if self.schema.er_graph_epoch == epoch
            && self.visible_er_schema().is_some()
            && !self.database_row_er_foreground()
        {
            self.schema.clear_er_view();
        }
    }

    pub fn close_er(&mut self) {
        self.schema.er_database_tab = None;
        self.schema.clear_er_view();
    }

    pub fn selected_table(&self) -> Option<String> {
        let tab = self.tabs.selected()?;
        (tab.kind == TabKind::Table).then(|| tab.title.clone())
    }

    pub fn add_column_draft(&mut self) {
        let Some(table) = self.selected_table() else {
            return;
        };
        let name = self.schema.draft_name.text.trim().to_owned();
        if name.is_empty() {
            return;
        }
        let sql_type = if self.schema.draft_type.text.trim().is_empty() {
            "text".to_owned()
        } else {
            self.schema.draft_type.text.trim().to_owned()
        };
        self.schema.column_drafts
            .entry(table)
            .or_default()
            .push(ColumnDraft::AddColumn { name, sql_type });
        self.schema.draft_name = TextEdit::new(String::new());
        self.schema.draft_type = TextEdit::new(String::new());
    }

    pub fn apply_column_drafts(&mut self) {
        let Some(table) = self.selected_table() else {
            return;
        };
        let Some(drafts) = self.schema.column_drafts.get(&table) else {
            return;
        };
        if drafts.is_empty() {
            return;
        }
        let sql = drafts
            .iter()
            .map(|draft| draft.sql(&table))
            .collect::<Vec<_>>()
            .join("\n");
        if self.workspace.apply_ddl(&table, &sql).is_ok() {
            self.schema.column_drafts.remove(&table);
            self.begin_structure_read(&table);
        }
    }

    pub fn add_retype_draft(&mut self) {
        let Some(table) = self.selected_table() else {
            return;
        };
        let column = self.schema.draft_name.text.trim().to_owned();
        if column.is_empty() {
            return;
        }
        let sql_type = if self.schema.draft_type.text.trim().is_empty() {
            "text".to_owned()
        } else {
            self.schema.draft_type.text.trim().to_owned()
        };
        self.schema.column_drafts
            .entry(table)
            .or_default()
            .push(ColumnDraft::ChangeType { column, sql_type });
        self.schema.draft_name = TextEdit::new(String::new());
        self.schema.draft_type = TextEdit::new(String::new());
    }
    pub fn save_workflow_through_host(
        &mut self,
        name: &str,
        steps: &[String],
    ) -> Result<(), String> {
        match self.desktop.save_workflow(name, steps) {
            Err(error) if error == DESKTOP_NOT_IMPLEMENTED && self.demo_fallback_allowed() => {
                self.workspace.save_workflow(name, steps)
            }
            outcome => outcome,
        }
    }

    pub fn workflow_form_slots(&self) -> WorkflowFormSlots<AppState> {
        WorkflowFormSlots {
            draft: AppState::workflow_draft,
            draft_mut: AppState::workflow_draft_mut,
            open: |s: &AppState| s.workflow.workflow_form_open,
            set_open: |s: &mut AppState, which| s.workflow.workflow_form_open = which,
            input_edits: |s: &mut AppState| &mut s.workflow.workflow_form_input_edits,
            input_edits_read: |s: &AppState| &s.workflow.workflow_form_input_edits,
            commands: AppState::workflow_command_definitions,
            databases: |s: &AppState| &s.workflow.workflow_form_databases,
            databases_loading: |s: &AppState| &s.workflow.workflow_form_databases_loading,
        }
    }

    pub fn reset_workflow_form_caches(&mut self) {
        self.workflow.workflow_form_open = None;
        self.workflow.workflow_form_input_edits.clear();
    }

    pub(crate) fn create_first_dashboard(&mut self, name: &str) {
        if self.active != Section::Dashboards {
            return;
        }
        self.dashboard.dashboard_create_error = self.desktop.create_first_native_dashboard(name).err();
    }

    pub(crate) fn begin_native_dashboard_report(&mut self) {
        if self.active != Section::Dashboards || self.dashboard.dashboard_report_open {
            return;
        }
        let Ok(Some(board)) = self.desktop.native_dashboard_board() else {
            return;
        };
        self.clear_dashboard_report_draft();
        self.dashboard.dashboard_report_open = true;
        if !self.uses_exact_dashboard_route()
            && self
                .desktop
                .supports_native_basic_dashboard_sql_draft(&board.id)
        {
            use crate::views::dashboard::native_basic_sql_draft::Draft;
            match Draft::prepare(self, &board.id) {
                Ok(draft) => self.dashboard.basic_dashboard_sql_draft = Some(draft),
                Err(_) => {
                    self.dashboard.stock_sql_prepare_failed = true;
                    self.dashboard.widget_error =
                        Some(crate::i18n::t("dashboard.reportNeedsConnection").into());
                }
            }
        } else {
            self.open_stock_sql_drawer(&board.id);
        }
    }

    pub(crate) fn retire_dashboard_sql_drawer(&mut self) {
        if self.dashboard.stock_sql_prepare_failed
            || self.dashboard.basic_dashboard_sql_draft.is_some()
            || self.dashboard.dashboard_sql_add.is_some()
        {
            self.cancel_native_dashboard_report();
        }
    }

    pub(crate) fn cancel_native_dashboard_report(&mut self) {
        if self.active == Section::Dashboards && self.dashboard.dashboard_report_open {
            self.clear_dashboard_report_draft();
            self.dashboard.dashboard_report_open = false;
        }
    }

    pub(crate) fn save_native_dashboard_report(&mut self) {
        if self.active != Section::Dashboards
            || !self.dashboard.dashboard_report_open
            || self.dashboard.stock_sql_prepare_failed
            || self.dashboard.dashboard_sql_add.is_some()
            || self.dashboard.basic_dashboard_sql_draft.is_some()
            || !matches!(self.desktop.native_dashboard_board(), Ok(Some(_)))
            || !self.desktop.native_dashboard_report_session_open()
        {
            return;
        }
        let saved = self
            .desktop
            .save_dashboard_widget(self.dashboard.widget_title.text.trim(), self.dashboard.widget_query.text.trim());
        if self.finish_dashboard_report_save(saved, false) {
            self.dashboard.dashboard_report_open = false;
        }
    }

    fn clear_dashboard_report_draft(&mut self) {
        self.dashboard.stock_sql_prepare_failed = false;
        if let Some(draft) = self.dashboard.basic_dashboard_sql_draft.take() {
            draft.cancel(self);
        }
        if let Some(draft) = self.dashboard.dashboard_sql_add.take() {
            self.desktop
                .release_native_dashboard_sql_add(&draft.owner.lease);
        }
        self.dashboard.widget_error = None;
        self.dashboard.widget_title = TextEdit::new(String::new());
        self.dashboard.widget_query = TextEdit::new(String::new());
    }

    pub fn save_widget_form(&mut self) {
        if self.active != Section::Dashboards {
            return;
        }
        let title = self.dashboard.widget_title.text.trim();
        let query = self.dashboard.widget_query.text.trim();
        let saved = match self.desktop.save_dashboard_widget(title, query) {
            Err(error) if error == DESKTOP_NOT_IMPLEMENTED && self.demo_fallback_allowed() => {
                self.workspace.save_dashboard_widget(title, query)
            }
            saved => saved,
        };
        self.finish_dashboard_report_save(saved, true);
    }

    fn finish_dashboard_report_save(
        &mut self,
        saved: Result<u64, String>,
        refresh_demo: bool,
    ) -> bool {
        match saved {
            Ok(_) => {
                self.clear_dashboard_report_draft();
                if refresh_demo && !self.desktop.supports_native_legacy_dashboard_report() {
                    self.refresh_widget_bars();
                }
                true
            }
            Err(error) => {
                self.dashboard.widget_error = Some(error);
                false
            }
        }
    }
}
