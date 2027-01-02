use super::*;

pub trait DashboardPort {
    desktop_fallback! {
        false;
        /// Authenticated, read-only persisted Dashboard snapshots and runs.
        /// No mutation or execution capability is implied.
        fn dashboard_read_only(&self) -> bool;
        fn begin_dashboard_inventory(&mut self, _generation: u64) -> bool;
        fn begin_dashboard_snapshot(&mut self, _generation: u64, _dashboard_id: &str) -> bool;
        fn begin_dashboard_run_index(
            &mut self, _generation: u64, _dashboard_id: &str, _widget_id: &str,
            _workflow_id: &str, _board_updated_at: &str,
        ) -> bool;
        fn begin_dashboard_recorded_run(
            &mut self, _generation: u64, _dashboard_id: &str, _widget_id: &str,
            _workflow_id: &str, _board_updated_at: &str, _run_id: &str,
        ) -> bool;
        fn supports_native_dashboard_integer_table(
            &self,
            _target: &native_dashboard_integer_table::Target,
        ) -> bool;
        fn begin_native_dashboard_integer_table(
            &mut self,
            _target: &native_dashboard_integer_table::Target,
            _action: native_dashboard_integer_table::Action,
        ) -> bool;
        fn native_dashboard_integer_table_display_current(
            &self,
            _target: &native_dashboard_integer_table::Target,
            _lease: &native_dashboard_integer_table::DisplayLease,
        ) -> bool;
        fn supports_native_legacy_dashboard_report(&self) -> bool;
        /// Snapshot-only hint; dispatch still must independently qualify.
        fn native_legacy_dashboard_report_available(
            &self,
            _request: &native_legacy_dashboard_report::RunRequest,
        ) -> bool;
        /// Standalone New Panel capability. A positive result does not replace the
        /// catalog and selected-owner checks at activation or publication.
        fn supports_native_dashboard_board_create(&self) -> bool;
        /// A cache-only affordance; exact board and disk are checked on rename.
        fn supports_native_dashboard_board_rename(&self) -> bool;
        /// The stock dashboard can open a confirmation for a persisted row.
        fn supports_native_dashboard_delete(&self) -> bool;
        fn native_dashboard_workflow_widget_qualified(
            &self,
            _ticket: native_dashboard_workflow_widget::Ticket,
        ) -> bool;
        fn begin_native_dashboard_workflow_widget(
            &mut self,
            _target: &native_dashboard_workflow_widget::Target,
            _operation: native_dashboard_workflow_widget::Operation,
        ) -> bool;
        /// Can the native SQL report's Save bind to a currently open session?
        /// A cached UI profile or merely saved connection does not count.
        fn native_dashboard_report_session_open(&self) -> bool;
    }

    desktop_fallback! {
        None;
        fn poll_native_dashboard_integer_table(
            &mut self,
        ) -> Option<(
            native_dashboard_integer_table::Target,
            native_dashboard_integer_table::Action,
            native_dashboard_integer_table::Outcome,
        )>;
        fn native_dashboard_integer_table_display_lease(
            &mut self,
            _target: &native_dashboard_integer_table::Target,
        ) -> Option<native_dashboard_integer_table::DisplayLease>;
        /// Exact saved presentation from this terminal display lease; never infers axes.
        fn native_dashboard_integer_chart_config(
            &self,
            _target: &native_dashboard_integer_table::Target,
            _lease: &native_dashboard_integer_table::DisplayLease,
        ) -> Option<ChartConfig>;
        fn native_dashboard_workflow_widget_scope(
            &self,
            _target: &native_dashboard_workflow_widget::Target,
        ) -> Option<native_dashboard_workflow_widget::Ticket>;
        fn poll_native_dashboard_workflow_widget(
            &mut self,
        ) -> Option<(
            native_dashboard_workflow_widget::Target,
            native_dashboard_workflow_widget::Operation,
            native_dashboard_workflow_widget::Outcome,
        )>;
        fn read_native_dashboard_projection_presentation(
            &self,
            _target: &native_dashboard_workflow_widget::Target,
            _ticket: native_dashboard_workflow_widget::Ticket,
        ) -> Option<native_dashboard_workflow_widget::ProjectionPresentationSnapshot>;
        fn read_native_dashboard_editor_details(
            &self,
            _target: &native_dashboard_widget_edit::Target,
        ) -> Option<native_dashboard_widget_edit::EditorDetails>;
        fn latest_native_dashboard_scheduled_run(
            &self,
            _board: &str,
            _widget: &str,
            _workflow: &str,
        ) -> Option<native_dashboard_widget_edit::ScheduledRun>;
        fn native_dashboard_editor_databases(
            &self,
            _connection: &str,
        ) -> Option<native_dashboard_sql_add::DatabaseOptions>;
    }

    fn release_native_dashboard_integer_display(
        &mut self,
        _target: &native_dashboard_integer_table::Target,
        _lease: &native_dashboard_integer_table::DisplayLease,
    ) {
    }

    desktop_fallback! {
        Err(DESKTOP_NOT_IMPLEMENTED.into());
        /// Local single-board presence; None is real absence, not unsupported,
        /// corrupt or another board. The demo's existing report route is separate.
        fn native_dashboard_board(&self) -> Result<Option<NativeDashboardBoard>, String>;
        /// Explicitly create the first local board without SQL, connection,
        /// workflow or report. An existing supported board is returned unchanged.
        fn create_first_native_dashboard(
            &mut self,
            _name: &str,
        ) -> Result<NativeDashboardBoard, String>;
        /// The dashboard's widgets from the host's dashboard use case (N13).
        /// A backend without this capability answers the fixed error.
        fn dashboard_widgets(&self) -> Result<Vec<DashboardWidget>, String>;
        /// One widget's chart data from the host (N13): labeled integers from
        /// the widget's query. Unsupported backends return the fixed error.
        fn widget_bars(&self, _id: u64) -> Result<Vec<(String, u32)>, String>;
    }

    desktop_fallback! {
        Err(native_dashboard_board_create::Error::Unavailable);
        /// Append one empty local board. Never creates or executes a widget.
        fn create_native_dashboard_board(
            &mut self,
            _request: native_dashboard_board_create::Request,
        ) -> Result<NativeDashboardBoard, native_dashboard_board_create::Error>;
        /// Cache-only default board identity, only when the old report-body path
        /// can represent all of its current contents without fallback.
        fn legacy_native_dashboard_report_board(
            &self,
        ) -> Result<Option<NativeDashboardBoard>, native_dashboard_board_create::Error>;
    }

    desktop_fallback! {
        Err(NativeDashboardCatalogError::Unsupported);
        /// List identities from the actual local dashboard repository, not the
        /// singleton report route. Empty means an available catalog with no boards.
        fn list_native_dashboard_boards(
            &self,
        ) -> Result<Vec<NativeDashboardBoard>, NativeDashboardCatalogError>;
        /// Resolve an existing board by its exact persisted ID. A missing ID is
        /// None; resolution never creates a board or falls back to a default.
        fn resolve_native_dashboard_board(
            &self,
            _id: &str,
        ) -> Result<Option<NativeDashboardBoard>, NativeDashboardCatalogError>;
        /// Resolve a real board and its widgets under the same snapshot and
        /// exact ID. This is readback only: no jobs, defaults, or writes.
        fn read_native_dashboard(
            &self,
            _id: &str,
        ) -> Result<Option<NativeDashboardReadback>, NativeDashboardCatalogError>;
    }

    /// Rename only the selected persisted board, never creating one.
    fn rename_native_dashboard_board(
        &mut self,
        _request: native_dashboard_board_rename::Request,
    ) -> Result<native_dashboard_board_rename::Outcome, native_dashboard_board_rename::Error> {
        Err(native_dashboard_board_rename::Error::Unavailable)
    }

    /// Persist exactly one manual Table widget referring to the saved
    /// workflow ID, without executing it or mutating the workflow definition.
    fn bind_native_workflow_dashboard(
        &mut self,
        _target: NativeWorkflowDashboardTarget,
        _workflow_id: &str,
        _run_id: &str,
    ) -> Result<NativeWorkflowDashboardBinding, NativeWorkflowDashboardBindError> {
        Err(NativeWorkflowDashboardBindError::Unsupported)
    }

    /// Compare-and-set persistence for the complete layout of one selected board.
    fn set_native_dashboard_layout(
        &mut self,
        _request: native_dashboard_layout::Request,
    ) -> Result<(), native_dashboard_layout::Error> {
        Err(native_dashboard_layout::Error::Unsupported)
    }

    desktop_fallback! {
        Err(native_dashboard_delete::Error::Unavailable);
        /// Review the exact visible entity without writing dashboard data.
        fn prepare_native_dashboard_delete(
            &self,
            _target: &native_dashboard_delete::Target,
        ) -> Result<native_dashboard_delete::Review, native_dashboard_delete::Error>;
        /// Apply only the review belonging to the currently confirmed catalog.
        fn confirm_native_dashboard_delete(
            &mut self,
            _review: &native_dashboard_delete::Review,
        ) -> Result<(), native_dashboard_delete::Error>;
    }

    fn save_native_dashboard_projection_presentation(
        &mut self,
        _target: &native_dashboard_workflow_widget::Target,
        _ticket: native_dashboard_workflow_widget::Ticket,
        _expected: native_dashboard_workflow_widget::ProjectionPresentationRevision,
        _choices: native_dashboard_workflow_widget::ProjectionPresentation,
    ) -> Result<
        native_dashboard_workflow_widget::ProjectionPresentationSnapshot,
        native_dashboard_widget_edit::Error,
    > {
        Err(native_dashboard_widget_edit::Error::Unsupported)
    }

    desktop_fallback! {
        Err(native_dashboard_widget_edit::ScheduleError::Unavailable);
        fn native_dashboard_schedule_grant(
            &self,
            _target: &native_dashboard_widget_edit::Target,
        ) -> Result<
            Option<native_dashboard_widget_edit::ScheduleGrant>,
            native_dashboard_widget_edit::ScheduleError,
        >;
        fn authorize_native_dashboard_schedule(
            &mut self,
            _target: &native_dashboard_widget_edit::Target,
            _revision: &str,
        ) -> Result<
            native_dashboard_widget_edit::ScheduleGrant,
            native_dashboard_widget_edit::ScheduleError,
        >;
        fn revoke_native_dashboard_schedule(
            &mut self,
            _target: &native_dashboard_widget_edit::Target,
        ) -> Result<(), native_dashboard_widget_edit::ScheduleError>;
    }

    fn native_dashboard_on_open_reports(&self, _board: &str) -> Vec<String> {
        Vec::new()
    }
}
