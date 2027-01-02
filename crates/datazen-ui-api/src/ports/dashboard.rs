use super::*;

pub trait DashboardPort {
    desktop_fallback! {
        false;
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
        fn native_legacy_dashboard_report_available(
            &self,
            _request: &native_legacy_dashboard_report::RunRequest,
        ) -> bool;
        fn supports_native_dashboard_board_create(&self) -> bool;
        fn supports_native_dashboard_board_rename(&self) -> bool;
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
        fn native_dashboard_board(&self) -> Result<Option<NativeDashboardBoard>, String>;
        fn create_first_native_dashboard(
            &mut self,
            _name: &str,
        ) -> Result<NativeDashboardBoard, String>;
        fn dashboard_widgets(&self) -> Result<Vec<DashboardWidget>, String>;
        fn widget_bars(&self, _id: u64) -> Result<Vec<(String, u32)>, String>;
    }

    desktop_fallback! {
        Err(native_dashboard_board_create::Error::Unavailable);
        fn create_native_dashboard_board(
            &mut self,
            _request: native_dashboard_board_create::Request,
        ) -> Result<NativeDashboardBoard, native_dashboard_board_create::Error>;
        fn legacy_native_dashboard_report_board(
            &self,
        ) -> Result<Option<NativeDashboardBoard>, native_dashboard_board_create::Error>;
    }

    desktop_fallback! {
        Err(NativeDashboardCatalogError::Unsupported);
        fn list_native_dashboard_boards(
            &self,
        ) -> Result<Vec<NativeDashboardBoard>, NativeDashboardCatalogError>;
        fn resolve_native_dashboard_board(
            &self,
            _id: &str,
        ) -> Result<Option<NativeDashboardBoard>, NativeDashboardCatalogError>;
        fn read_native_dashboard(
            &self,
            _id: &str,
        ) -> Result<Option<NativeDashboardReadback>, NativeDashboardCatalogError>;
    }

    fn rename_native_dashboard_board(
        &mut self,
        _request: native_dashboard_board_rename::Request,
    ) -> Result<native_dashboard_board_rename::Outcome, native_dashboard_board_rename::Error> {
        Err(native_dashboard_board_rename::Error::Unavailable)
    }

    fn bind_native_workflow_dashboard(
        &mut self,
        _target: NativeWorkflowDashboardTarget,
        _workflow_id: &str,
        _run_id: &str,
    ) -> Result<NativeWorkflowDashboardBinding, NativeWorkflowDashboardBindError> {
        Err(NativeWorkflowDashboardBindError::Unsupported)
    }

    fn set_native_dashboard_layout(
        &mut self,
        _request: native_dashboard_layout::Request,
    ) -> Result<(), native_dashboard_layout::Error> {
        Err(native_dashboard_layout::Error::Unsupported)
    }

    desktop_fallback! {
        Err(native_dashboard_delete::Error::Unavailable);
        fn prepare_native_dashboard_delete(
            &self,
            _target: &native_dashboard_delete::Target,
        ) -> Result<native_dashboard_delete::Review, native_dashboard_delete::Error>;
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
