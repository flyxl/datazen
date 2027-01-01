//! Legacy workspace operations used by the in-memory fallback. Desktop and Web
//! adapters retain their separate production ports.

use crate::{
    Catalog, ColumnFilter, ColumnSort, ColumnSpec, CompareObject, ConnectionDraft,
    ConnectionProfile, DashboardWidget, ForeignKeySpec, IndexSpec, ProgressSnapshot, Session,
    Snippet, TablePage, Workflow, WorkflowStepResult,
};

/// Runs SQL against the workspace. The memory implementation answers a few
/// fixed statements; unknown SQL is an error that changes no state.
pub trait QueryApi {
    fn execute(&mut self, sql: &str) -> Result<TablePage, String>;
}

pub trait WorkspaceApi {
    fn connections(&self) -> &[ConnectionProfile];
    fn session(&self) -> Option<&Session>;
    fn catalog(&self) -> Catalog;
    /// The table's DDL as one string the page shows verbatim. An empty string
    /// means the port cannot produce DDL; an unknown table is an error.
    fn table_ddl(&self, table: &str) -> Result<String, String>;
    /// The table's columns: one entry per column, in the table's order.
    fn table_columns(&self, table: &str) -> Result<Vec<ColumnSpec>, String>;
    /// The table's indexes; a compound index keeps its column order.
    fn table_indexes(&self, table: &str) -> Result<Vec<IndexSpec>, String>;
    /// The table's foreign keys; a compound key is not split.
    fn table_foreign_keys(&self, table: &str) -> Result<Vec<ForeignKeySpec>, String>;
    /// Save a connection from the form: name, engine, address. It goes into
    /// the port only, never the system keychain. A missing address is refused.
    fn save_connection(&mut self, draft: &ConnectionDraft) -> Result<(), String>;
    /// The saved SQL snippets.
    fn snippets(&self) -> Vec<Snippet>;
    /// Create a snippet; an existing name is refused.
    fn save_snippet(&mut self, name: &str, sql: &str) -> Result<(), String>;
    /// Change a snippet's SQL; an unknown name is refused.
    fn update_snippet(&mut self, name: &str, sql: &str) -> Result<(), String>;
    /// Delete a snippet; an unknown name is refused.
    fn delete_snippet(&mut self, name: &str) -> Result<(), String>;
    /// Start an export job for a format and a range. A missing range gets no
    /// job at all.
    fn start_export(&mut self, format: &str, range: &str) -> Result<u64, String>;
    /// One job's progress snapshot, if the job exists. The memory port
    /// advances the job one step per read.
    fn job_progress(&mut self, job: u64) -> Option<ProgressSnapshot>;
    /// Start a backup of the connected database.
    fn start_backup(&mut self) -> Result<u64, String>;
    /// D1: the two endpoints of a sync. Unknown endpoints, or the same endpoint
    /// twice, are refused.
    fn sync_endpoints(&mut self, source: &str, target: &str) -> Result<(), String>;
    /// The tables a connection can see, without opening a session.
    fn connection_tables(&self, connection: &str) -> Vec<String>;
    /// D4: a read-only preview page of one table, as the sync would copy it.
    fn sync_preview(&mut self, source: &str, table: &str) -> Result<TablePage, String>;
    /// D5: run the sync as a job. No tables selected, no job.
    fn run_sync(&mut self, source: &str, target: &str, tables: &[String]) -> Result<u64, String>;
    /// D6: the source's objects, marked when the target has the same name.
    fn compare_objects(&self, source: &str, target: &str) -> Result<Vec<CompareObject>, String>;
    /// D7: the plan as text — one statement per object the target lacks.
    /// An empty string means no differences.
    fn compare_plan(&self, source: &str, target: &str) -> Result<String, String>;
    /// D8: run the plan as a job. An empty plan has nothing to apply; the
    /// replica cannot create analytics tables, so that plan's job fails and
    /// the difference stays.
    fn run_compare_plan(&mut self, plan: &str) -> Result<u64, String>;
    /// D10: run the transfer as a job. No pairs, no job.
    fn run_transfer(&mut self, pairs: &[(String, String)]) -> Result<u64, String>;
    /// W1: the dashboard's widgets.
    fn dashboard_widgets(&self) -> Vec<DashboardWidget>;
    /// W2: save a widget (a title and its query text); an empty title is
    /// refused. Returns the widget's id.
    fn save_dashboard_widget(&mut self, title: &str, query: &str) -> Result<u64, String>;
    /// W2: the widget's chart data: labeled integers from the port.
    fn widget_bars(&self, id: u64) -> Result<Vec<(String, u32)>, String>;
    /// W4: the workflows, sorted by name.
    fn workflows(&self) -> Vec<Workflow>;
    /// W5: save a workflow by name (an edit replaces the stored steps).
    fn save_workflow(&mut self, name: &str, steps: &[String]) -> Result<(), String>;
    /// W7: run a workflow; every step reports name, success and one summary
    /// line. The memory port fails steps that apply anything.
    fn run_workflow(&mut self, name: &str) -> Result<Vec<WorkflowStepResult>, String>;
    /// Stop a running job. A stopped job reports "stopped" from then on.
    fn stop_job(&mut self, job: u64) -> Result<(), String>;
    /// Apply a DDL script to the table. The port records what it applied; a
    /// failure changes nothing.
    fn apply_ddl(&mut self, table: &str, sql: &str) -> Result<(), String>;
    /// The DDL scripts this port has applied, in order.
    fn applied_ddl(&self) -> Vec<String>;
    fn connect(&mut self, id: &str) -> Result<(), String>;
    fn disconnect(&mut self);
    fn open_table(
        &mut self,
        table: &str,
        page: u32,
        page_size: u32,
        sort: Option<&ColumnSort>,
        filter: Option<&ColumnFilter>,
    ) -> Result<TablePage, String>;
    fn stage_cell(&mut self, row: u32, column: &str, value: String) -> Result<(), String>;
    /// Open a read-only query result page. While it is open, staging is rejected.
    fn open_result(&mut self, columns: Vec<String>, rows: Vec<Vec<String>>) -> TablePage;
    /// Apply every staged edit to the stored rows and report how many landed.
    fn commit_staged(&mut self) -> Result<u32, String>;
    /// Drop every staged edit; the stored rows keep their values.
    fn rollback_staged(&mut self);
}
