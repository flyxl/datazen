//! AppState method implementations.

#![allow(unused_imports)]
use crate::constants::*;
use crate::data_grid::DataGrid;
use crate::sql_editor::SqlEditor;
use crate::state_def::*;
use crate::types::{Section, TableView, Tool};
use crate::views::next_connection;
use crate::views::workflow_yaml;
use crate::views::WorkflowExecutionResult;
use crate::views::WorkflowFormSlots;
use crate::{icons, splitter};
use datazen_ui_api::{
    AdapterDelivery, AdapterJob, Catalog, ColumnDraft, ColumnFilter, ColumnSort, ConnectionProfile,
    DashboardWidget, DesktopAdapter, MemoryWorkspace, ProgressSnapshot, QueryApi, Setting,
    SettingsApi, TabKind, TablePage, Tabs, UnimplementedAdapter, Workflow, WorkflowStepResult,
    WorkspaceApi, DESKTOP_NOT_IMPLEMENTED,
};
use rune::tok::{self, type_};
use rune::{
    col, oklch, row, text, text_input, App, AppSpec, Color, Cx, El, FileDialogOptions,
    FileDialogResult, Ime, Key, KeyEvent, TextEdit, Titlebar, Tx,
};

#[derive(PartialEq, Eq)]
enum ErTabOwner {
    Sqlite(datazen_ui_api::native_sql_close::Owner),
    Navigator(datazen_ui_api::native_navigator_objects::Attachment),
}

/// One owned Navigator ER tab. A parked tab keeps its identity, not
/// the mounted canvas, active clipboard surface or asynchronous read lease.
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

impl AppState {
    pub fn host_workflows(&self) -> Vec<Workflow> {
        self.desktop
            .workflows()
            .unwrap_or_else(|_| self.workspace.workflows())
    }

    /// The dashboard's widgets in force (N13): the host's dashboard once it
    /// persists one, the memory port's while it does not.
    pub fn host_widgets(&self) -> Vec<DashboardWidget> {
        self.desktop
            .dashboard_widgets()
            .unwrap_or_else(|_| self.workspace.dashboard_widgets())
    }

    /// One widget's chart data (N13): the host's when its dashboard answers,
    /// the memory port's otherwise.
    pub fn host_widget_bars(&self, id: u64) -> Vec<(String, u32)> {
        self.desktop
            .widget_bars(id)
            .unwrap_or_else(|_| self.workspace.widget_bars(id).unwrap_or_default())
    }

    /// One structure read with the host first (N10): the live catalog's
    /// answer when the host has one, the memory port's otherwise. E1: the
    /// views no longer call these — the job fills the cache they render,
    /// and these serve the declined path (the demo process's memory port,
    /// memory-speed) that fills the same cache on the spot.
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

    /// Write one setting: the host's use case first (N8); its fixed
    /// not-implemented error means the demo process, and the memory port
    /// answers instead; any other failure is real and the caller shows it.
    /// Open the ER diagram for the current schema: the selected table's schema,
    /// else the first.
    pub fn open_er(&mut self) {
        let catalog = self.catalog();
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
                .er_database_tab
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

    /// Open or select the exact SQLite database-row tab. Do not select a
    /// fallback schema or take ownership of legacy toolbar-only routes.
    pub(crate) fn open_sqlite_database_er_tab(
        &mut self,
        database: &str,
        owner: datazen_ui_api::native_sql_close::Owner,
        opener: String,
    ) -> Option<u32> {
        if database != "main" {
            return None;
        }
        self.open_navigator_er_tab(
            (database.to_owned(), database.to_owned()),
            ErTabOwner::Sqlite(owner),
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
            || self.native_kv.is_some()
            || !self.er_database_scope_current(&owner, &scope)
        {
            return None;
        }
        let _ = self.retire_stale_database_row_er();
        if let Some(tab) = &self.er_database_tab {
            let id = tab.id;
            if tab.scope == scope && tab.owner == owner {
                if let Some(tab) = &mut self.er_database_tab {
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
        self.er_database_tab = Some(ErDatabaseTab {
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
        if self.connect_loading.is_some()
            || self.native_kv.is_some()
            || self.sql_close_request.is_some()
        {
            return false;
        }
        let current_owner = match owner {
            ErTabOwner::Sqlite(owner) => {
                scope.0 == "main"
                    && scope.1 == "main"
                    && self.desktop_connection.as_ref() == Some(&owner.connection_id)
                    && self.navigator_value_search_session_generation
                        == Some(owner.session_generation)
                    && self.desktop.native_sql_close_owner().as_ref() == Some(owner)
            }
            ErTabOwner::Navigator(owner) => {
                owner.relation_reads
                    && self.desktop_connection.as_ref() == Some(&owner.connection)
                    && self.navigator_value_search_session_generation == Some(owner.generation)
                    && self.desktop.native_navigator_objects_attachment().as_ref() == Some(owner)
                    && (owner.default_database.as_ref() == Some(&scope.0)
                        || owner.object_databases.contains(&scope.0))
            }
        };
        current_owner
            && self.desktop_catalog.as_ref().is_some_and(|catalog| {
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
            .tabs()
            .iter()
            .any(|t| t.id == tab.id && t.kind == TabKind::Object)
            && self.er_database_scope_current(&tab.owner, &tab.scope)
    }

    pub(crate) fn database_er_tab_id(&self) -> Option<u32> {
        self.er_database_tab.as_ref().map(|tab| tab.id)
    }

    pub(crate) fn database_er_tab_connection(&self, id: u32) -> Option<&str> {
        let tab = self.er_database_tab.as_ref().filter(|tab| tab.id == id)?;
        match &tab.owner {
            ErTabOwner::Sqlite(owner) => Some(owner.connection_id.as_str()),
            ErTabOwner::Navigator(owner) => Some(owner.connection.as_str()),
        }
    }

    pub(crate) fn database_er_tab_lease(&self, id: u32) -> Option<std::rc::Rc<()>> {
        self.er_database_tab
            .as_ref()
            .filter(|tab| tab.id == id && self.er_database_tab_current(tab))
            .map(|tab| tab.lease.clone())
    }

    pub(crate) fn activate_database_er_tab(&mut self, id: u32, lease: &std::rc::Rc<()>) -> bool {
        self.active == Section::Workspace
            && self.native_kv.is_none()
            && self
                .database_er_tab_lease(id)
                .is_some_and(|current| std::rc::Rc::ptr_eq(&current, lease))
            && self.select_tab(id)
    }

    /// Called on the ordinary workspace selection path, after Query parking.
    /// Inactive ER must not leave er_schema populated: other grid views use
    /// that field to discriminate their mounted input/selection owners.
    pub(crate) fn sync_er_to_selected_tab(&mut self) {
        let target = self.er_database_tab.as_ref().filter(|tab| {
            self.tabs
                .selected()
                .is_some_and(|selected| selected.id == tab.id)
                && self.er_database_tab_current(tab)
        });
        if let Some(tab) = target {
            if !tab.mounted {
                let scope = tab.scope.clone();
                let mounted = self.mount_er_schema(&scope.0, &scope.1);
                if let Some(tab) = self.er_database_tab.as_mut() {
                    tab.mounted = mounted;
                }
            }
            return;
        }
        if let Some(tab) = self.er_database_tab.as_mut() {
            tab.mounted = false;
        }
        self.clear_er_view();
    }

    fn mount_er_schema(&mut self, database: &str, schema: &str) -> bool {
        let catalog = self.catalog();
        let Some(tables) = catalog
            .databases
            .iter()
            .find(|db| db.name == database)
            .and_then(|db| db.schemas.iter().find(|node| node.name == schema))
            .map(|node| node.tables.clone())
        else {
            return false;
        };
        self.clear_er_view();
        self.er_schema = Some((database.to_owned(), schema.to_owned()));
        self.er_auto_fit_pending = !tables.is_empty();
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
            && self.native_kv.is_none()
            && self.er_database_tab.as_ref().is_some_and(|tab| {
                tab.mounted
                    && self
                        .tabs
                        .selected()
                        .is_some_and(|selected| selected.id == tab.id)
                    && self.er_schema.as_ref() == Some(&tab.scope)
                    && self.er_database_tab_current(tab)
            })
    }

    pub(crate) fn database_er_focus(&self) -> Option<&datazen_ui_api::native_er_catalog::Identity> {
        self.database_row_er_foreground()
            .then(|| self.er_database_tab.as_ref()?.focus.as_ref())
            .flatten()
    }

    pub(crate) fn focus_database_er_table(
        &mut self,
        relation: datazen_ui_api::native_er_catalog::Identity,
    ) {
        if !self.database_row_er_foreground() {
            return;
        }
        let Some(tab) = self.er_database_tab.as_mut() else {
            return;
        };
        if tab.focus.as_ref() != Some(&relation) {
            tab.focus = Some(relation);
            // Disarm old canvas callbacks and pending export pickers even
            // when two focused nodes induce the same visible graph. Leave
            // mounted metadata, pins, search and camera as the user set them.
            self.er_graph_epoch = self.er_graph_epoch.wrapping_add(1);
        }
    }

    pub(crate) fn visible_er_schema(&self) -> Option<&(String, String)> {
        if self.active != Section::Workspace || self.native_kv.is_some() {
            return None;
        }
        if self.er_database_tab.as_ref().is_some_and(|tab| {
            tab.mounted
                || self
                    .tabs
                    .selected()
                    .is_some_and(|selected| selected.id == tab.id)
        }) {
            return self
                .er_schema
                .as_ref()
                .filter(|_| self.database_row_er_foreground());
        }
        self.er_schema
            .as_ref()
            .filter(|_| !crate::views::query_selected(self))
    }

    pub(crate) fn retire_stale_database_row_er(&mut self) -> bool {
        let stale = self
            .er_database_tab
            .as_ref()
            .filter(|tab| !self.er_database_tab_current(tab))
            .map(|tab| tab.id);
        stale.is_some_and(|id| self.close_database_er_tab(id))
    }

    pub(crate) fn close_database_er_tab(&mut self, id: u32) -> bool {
        let Some(tab) = self.er_database_tab.take_if(|tab| tab.id == id) else {
            return false;
        };
        let active = self
            .tabs
            .selected()
            .is_some_and(|selected| selected.id == id);
        // React picks the tab occupying the removed position (the right
        // neighbor), or the last tab on its left when closing the last.
        let next = active
            .then(|| er_close_neighbor(self.tabs.tabs(), id))
            .flatten();
        let removed = self.tabs.close(id);
        if tab.mounted {
            self.clear_er_view();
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
        let id = self.er_database_tab.as_ref().and_then(|tab| {
            let owned = match &tab.owner {
                ErTabOwner::Sqlite(owner) => owner.connection_id == connection_id,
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
        let Some(tab) = self.er_database_tab.as_ref().filter(|tab| {
            tab.id == id
                && std::rc::Rc::ptr_eq(&tab.lease, lease)
                && self.er_database_tab_current(tab)
        }) else {
            return;
        };
        if self.active != Section::Workspace || self.native_kv.is_some() {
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
        if self.er_graph_epoch == epoch
            && self.visible_er_schema().is_some()
            && !self.database_row_er_foreground()
        {
            self.clear_er_view();
        }
    }

    /// Session teardown removes any parked SQLite ER descriptor too.
    pub fn close_er(&mut self) {
        self.er_database_tab = None;
        self.clear_er_view();
    }

    fn clear_er_view(&mut self) {
        self.er_layered_cache.clear();
        self.er_metadata = Default::default();
        self.er_open_menu.close();
        #[cfg(not(target_arch = "wasm32"))]
        self.er_native_export.clear();
        self.er_schema = None;
        self.er_selected = None;
        self.er_search.clear();
        self.er_zoom = 1.0;
        self.er_pan = (0.0, 0.0);
        self.er_positions.clear();
        self.er_graph_epoch = self.er_graph_epoch.wrapping_add(1);
        self.er_graph_interaction.reset();
        self.er_auto_fit_pending = false;
        self.er_collapsed_overrides.clear();
    }

    /// The selected table tab's title, if any.
    pub fn selected_table(&self) -> Option<String> {
        let tab = self.tabs.selected()?;
        (tab.kind == TabKind::Table).then(|| tab.title.clone())
    }

    /// Queue an add-column draft from the draft inputs.
    pub fn add_column_draft(&mut self) {
        let Some(table) = self.selected_table() else {
            return;
        };
        let name = self.draft_name.text.trim().to_owned();
        if name.is_empty() {
            return;
        }
        let sql_type = if self.draft_type.text.trim().is_empty() {
            "text".to_owned()
        } else {
            self.draft_type.text.trim().to_owned()
        };
        self.column_drafts
            .entry(table)
            .or_default()
            .push(ColumnDraft::AddColumn { name, sql_type });
        self.draft_name = TextEdit::new(String::new());
        self.draft_type = TextEdit::new(String::new());
    }

    /// Apply the table's drafts through the port. A failure keeps the drafts.
    pub fn apply_column_drafts(&mut self) {
        let Some(table) = self.selected_table() else {
            return;
        };
        let Some(drafts) = self.column_drafts.get(&table) else {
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
            self.column_drafts.remove(&table);
            // E1: the applied DDL changed the table's structure — the cache
            // the views render is refetched through the same job path.
            self.begin_structure_read(&table);
        }
    }

    /// Queue a retype draft for the column named in the draft inputs.
    pub fn add_retype_draft(&mut self) {
        let Some(table) = self.selected_table() else {
            return;
        };
        let column = self.draft_name.text.trim().to_owned();
        if column.is_empty() {
            return;
        }
        let sql_type = if self.draft_type.text.trim().is_empty() {
            "text".to_owned()
        } else {
            self.draft_type.text.trim().to_owned()
        };
        self.column_drafts
            .entry(table)
            .or_default()
            .push(ColumnDraft::ChangeType { column, sql_type });
        self.draft_name = TextEdit::new(String::new());
        self.draft_type = TextEdit::new(String::new());
    }
    /// Save the workflow the visual form carries — the form's footer Save
    /// (React's `onSave` caller: `workflowDraftToDefinition` →
    /// `workflowSave`): the draft's name and its steps through the host's
    /// registry use case (N13), the memory port under it. A successful save
    /// closes the edit panel, writes the feedback line and reloads the list
    /// (the page's `handleSave`); a failure writes the feedback line
    /// (React's catch). The lite editor's own save (of `workflow_editing`)
    /// went with the lite page this port replaced.
    pub fn save_workflow_form(&mut self) {
        let name = self.workflow_draft.name_trimmed().to_owned();
        let steps = crate::views::workflow_page::workflow_draft_to_steps(&self.workflow_draft);
        match self.save_workflow_through_host(&name, &steps) {
            Ok(()) => {
                let active = self.workflow_active_panel.clone();
                if let Some(id) = active {
                    if matches!(
                        self.workflow_panels.iter().find(|panel| panel.id() == id),
                        Some(crate::views::workflow_page::WorkflowPanel::Edit(_))
                    ) {
                        self.close_workflow_panel(&id);
                    }
                }
                // React's 2s feedback reset is the timer seam — the line
                // stays until the next feedback write.
                self.workflow_feedback = crate::i18n::t("workflows.saved").to_owned();
                self.fetch_workflow_list();
            }
            Err(error) => {
                self.workflow_feedback = error;
            }
        }
    }

    /// The registry save both workflow save halves share (the lite editor's
    /// save and this port's edit-pane/form saves): the host's use case first
    /// (N13); its fixed not-implemented error means the demo process, and the
    /// memory port answers instead.
    pub fn save_workflow_through_host(
        &mut self,
        name: &str,
        steps: &[String],
    ) -> Result<(), String> {
        match self.desktop.save_workflow(name, steps) {
            Ok(()) => Ok(()),
            Err(error) if error == DESKTOP_NOT_IMPLEMENTED => {
                self.workspace.save_workflow(name, steps)
            }
            Err(error) => Err(error),
        }
    }

    /// The form's footer Cancel (React's `onCancel` → the caller's
    /// `closePanel`): the edit panel closes and the form's interaction
    /// state resets with the unmount; the run read the lite editor cleared
    /// goes with it — the compact variant's own tests pin that half. The
    /// page's own edit-pane Cancel is the shared action bar's
    /// (`close_edit_panel`, React's page-level `closePanel` exactly).
    pub fn close_workflow_editor(&mut self) {
        let active = self.workflow_active_panel.clone();
        if let Some(id) = active {
            self.close_workflow_panel(&id);
        }
        self.reset_workflow_form_caches();
        self.workflow_results.clear();
        self.workflow_execution = None;
        self.workflow_step_expanded.clear();
        self.workflow_step_chart.clear();
    }

    /// T019: one run's answers land together — the lite step report the
    /// summary rows read, and the projection the execution-result panel
    /// renders from. T145: the page's executing run panel takes the answer
    /// too (React's `setPanels` in `runWorkflowInPanel`) and re-seeds the
    /// step view at the order's first shown step.
    pub fn set_workflow_results(&mut self, results: Vec<WorkflowStepResult>) {
        let report = WorkflowExecutionResult::from_step_results(&results);
        self.set_workflow_report(results, report, None);
    }

    pub(crate) fn set_native_workflow_report(&mut self, result: datazen_ui_api::NativeWorkflowRun) {
        let Some((panel_id, saved_id)) = self.workflow_pending_native_run.take() else {
            return; // canceled/closed pane, never deliver to a new or legacy pane
        };
        if saved_id != result.workflow_id
            || self.workflow_saved_panel_ids.get(&panel_id) != Some(&saved_id)
        {
            self.clear_workflow_results();
            self.workflow_operation_error =
                Some("The workflow result did not match the saved ID.".into());
            return;
        }
        let report = WorkflowExecutionResult::from_native_report(result.report);
        self.set_workflow_report(
            result.summaries,
            report,
            Some((panel_id, result.history_run_id)),
        );
    }

    fn set_workflow_report(
        &mut self,
        results: Vec<WorkflowStepResult>,
        report: WorkflowExecutionResult,
        delivery: Option<(String, Option<String>)>,
    ) {
        self.retire_workflow_csv_picker();
        self.workflow_execution = Some(report);
        self.workflow_results = results;
        let order = self.workflow_step_order();
        let answer = self.workflow_execution.clone();
        if let Some(panel) = self
            .workflow_panels
            .iter_mut()
            .find_map(|panel| match panel {
                crate::views::workflow_page::WorkflowPanel::Run(run)
                    if run.is_executing
                        && delivery
                            .as_ref()
                            .is_none_or(|(panel_id, _)| panel_id == &run.id) =>
                {
                    Some(run)
                }
                _ => None,
            })
        {
            let run_id = delivery
                .and_then(|(_, run_id)| run_id)
                .filter(|_| answer.as_ref().is_some_and(|report| report.success));
            self.workflow_add_dashboard
                .set_run_provenance(panel.id.clone(), run_id);
            panel.is_executing = false;
            panel.result = answer;
            self.workflow_active_step = self.workflow_execution.as_ref().and_then(|result| {
                crate::views::workflow_page::first_shown_index(result.steps.len(), order)
            });
        }
    }

    /// T019: a failed run reports nothing; both reads of it go together.
    /// T145: the catch branch resets the executing panel (React's
    /// `isExecuting: false`).
    pub fn clear_workflow_results(&mut self) {
        self.retire_workflow_csv_picker();
        self.workflow_pending_native_run = None;
        self.workflow_results.clear();
        self.workflow_execution = None;
        for panel in &mut self.workflow_panels {
            if let crate::views::workflow_page::WorkflowPanel::Run(run) = panel {
                if run.is_executing {
                    self.workflow_add_dashboard.forget_panel(&run.id);
                }
                run.is_executing = false;
            }
        }
    }

    /// T019: the execution-result panel's per-row expansion state.
    pub fn toggle_workflow_step_expanded(&mut self, step_id: &str) {
        if !self.workflow_step_expanded.remove(step_id) {
            self.workflow_step_expanded.insert(step_id.to_owned());
        }
    }

    /// T019: the execution-result panel's per-row table/chart view state.
    pub fn set_workflow_step_chart(&mut self, step_id: &str, chart: bool) {
        self.retire_workflow_csv_picker();
        if chart {
            self.workflow_step_chart.insert(step_id.to_owned());
        } else {
            self.workflow_step_chart.remove(step_id);
            *self.workflow_chart_renderers.get_mut() = None;
        }
    }

    /// T070: the visual workflow form's slots over the real state — the
    /// wiring [`WorkflowForm`] consumes. The page's edit pane (T145) is the
    /// production caller; the form's tests drive the same slots.
    pub fn workflow_form_slots(&self) -> WorkflowFormSlots<AppState> {
        WorkflowFormSlots {
            draft: |s: &AppState| &s.workflow_draft,
            draft_mut: |s: &mut AppState| &mut s.workflow_draft,
            open: |s: &AppState| s.workflow_form_open,
            set_open: |s: &mut AppState, which| s.workflow_form_open = which,
            input_edits: |s: &mut AppState| &mut s.workflow_form_input_edits,
            input_edits_read: |s: &AppState| &s.workflow_form_input_edits,
            commands: |s: &AppState| &s.workflow_form_commands,
            commands_loading: |s: &AppState| &s.workflow_form_commands_loading,
            databases: |s: &AppState| &s.workflow_form_databases,
            databases_loading: |s: &AppState| &s.workflow_form_databases_loading,
            on_save: |s: &mut AppState| s.save_workflow_form(),
            on_cancel: |s: &mut AppState| s.close_workflow_editor(),
        }
    }

    /// T070: the form's ephemeral interaction state (React resets it by
    /// unmounting the form — the AI panel's `showForm` toggle); the draft
    /// itself stays. The page's edit-panel lifecycle (T145) is the production
    /// caller.
    pub fn reset_workflow_form_caches(&mut self) {
        self.workflow_form_open = None;
        self.workflow_form_input_edits.clear();
    }

    /// W7: run a workflow; the results list below is read-only.
    /// T8: the host's engine runs as a job (every step kind it supports); a
    /// declined job falls back to the sync paths — the host's N13 runner,
    /// then the memory port's demo runner.
    ///
    /// T145: the lite editor's run entry (`run_edited_workflow`) went with
    /// the lite page; the page's run core (`run_workflow_by_name` in
    /// `workflow_page_state.rs`) is this same path, and the answer lands
    /// through `set_workflow_results`, which also resolves the page's
    /// executing run panel.
    pub fn next_workflow_generation(&mut self) -> u32 {
        self.workflow_generation += 1;
        self.workflow_generation
    }

    /// Explicitly create the first real local board. A stale control cannot
    /// create a board after leaving the Dashboard route.
    pub(crate) fn create_first_dashboard(&mut self, name: &str) {
        if self.active != Section::Dashboards {
            return;
        }
        self.dashboard_create_error = self.desktop.create_first_native_dashboard(name).err();
    }

    pub(crate) fn begin_native_dashboard_report(&mut self) {
        if self.active != Section::Dashboards || self.dashboard_report_open {
            return;
        }
        let Ok(Some(board)) = self.desktop.native_dashboard_board() else {
            return;
        };
        self.clear_dashboard_report_draft();
        self.dashboard_report_open = true;
        if !self.uses_exact_dashboard_route()
            && self
                .desktop
                .supports_native_basic_dashboard_sql_draft(&board.id)
        {
            use crate::views::dashboard::native_basic_sql_draft::Draft;
            match Draft::prepare(self, &board.id) {
                Ok(draft) => self.basic_dashboard_sql_draft = Some(draft),
                Err(_) => {
                    self.stock_sql_prepare_failed = true;
                    self.widget_error =
                        Some(crate::i18n::t("dashboard.reportNeedsConnection").into());
                }
            }
        } else {
            self.open_stock_sql_drawer(&board.id);
        }
    }

    pub(crate) fn retire_dashboard_sql_drawer(&mut self) {
        if self.stock_sql_prepare_failed
            || self.basic_dashboard_sql_draft.is_some()
            || self.dashboard_sql_add.is_some()
        {
            self.cancel_native_dashboard_report();
        }
    }

    pub(crate) fn cancel_native_dashboard_report(&mut self) {
        if self.active == Section::Dashboards && self.dashboard_report_open {
            self.clear_dashboard_report_draft();
            self.dashboard_report_open = false;
        }
    }

    pub(crate) fn save_native_dashboard_report(&mut self) {
        if self.active != Section::Dashboards
            || !self.dashboard_report_open
            || self.stock_sql_prepare_failed
            || self.dashboard_sql_add.is_some()
            || self.basic_dashboard_sql_draft.is_some()
            || !matches!(self.desktop.native_dashboard_board(), Ok(Some(_)))
            || !self.desktop.native_dashboard_report_session_open()
        {
            return;
        }
        let saved = self
            .desktop
            .save_dashboard_widget(self.widget_title.text.trim(), self.widget_query.text.trim());
        if self.finish_dashboard_report_save(saved, false) {
            self.dashboard_report_open = false;
        }
    }

    fn clear_dashboard_report_draft(&mut self) {
        self.stock_sql_prepare_failed = false;
        if let Some(draft) = self.basic_dashboard_sql_draft.take() {
            draft.cancel(self);
        }
        if let Some(draft) = self.dashboard_sql_add.take() {
            self.desktop
                .release_native_dashboard_sql_add(&draft.owner.lease);
        }
        self.widget_error = None;
        self.widget_title = TextEdit::new(String::new());
        self.widget_query = TextEdit::new(String::new());
    }

    /// Save the widget form. An empty title is refused. The host's
    /// dashboard use case runs first (N13); its fixed not-implemented error
    /// means the demo process, and the memory port answers instead; any
    /// other failure is real and the form shows it.
    pub fn save_widget_form(&mut self) {
        let title = self.widget_title.text.trim().to_owned();
        let query = self.widget_query.text.trim().to_owned();
        let saved = match self.desktop.save_dashboard_widget(&title, &query) {
            Ok(id) => Ok(id),
            Err(error) if error == DESKTOP_NOT_IMPLEMENTED => {
                self.workspace.save_dashboard_widget(&title, &query)
            }
            Err(error) => Err(error),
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
                // React hidden-SQL Add persists without running any card. Only
                // the older demo form retains its in-memory auto-refresh.
                if refresh_demo && !self.desktop.supports_native_legacy_dashboard_report() {
                    self.refresh_widget_bars();
                }
                true
            }
            Err(error) => {
                self.widget_error = Some(error);
                false
            }
        }
    }
}
