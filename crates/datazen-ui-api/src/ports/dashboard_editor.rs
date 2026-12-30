use super::*;

pub trait DashboardEditorPort {
    desktop_fallback! {
        Err(native_dashboard_widget_edit::Error::Unsupported);
        fn commit_native_dashboard_report_edit(
            &mut self,
            _request: native_dashboard_widget_edit::EditReport,
        ) -> Result<native_dashboard_widget_edit::EditedReport, native_dashboard_widget_edit::Error>;
        fn prepare_native_dashboard_widget_title(
            &mut self,
            _target: native_dashboard_widget_edit::Target,
        ) -> Result<native_dashboard_widget_edit::Prepared, native_dashboard_widget_edit::Error>;
        fn commit_native_dashboard_widget_title(
            &mut self,
            _lease_id: native_dashboard_widget_edit::LeaseId,
            _new_title: &str,
        ) -> Result<native_dashboard_widget_edit::Outcome, native_dashboard_widget_edit::Error>;
        fn prepare_native_dashboard_report(
            &mut self,
            _board: &str,
        ) -> Result<native_dashboard_widget_edit::PreparedReport, native_dashboard_widget_edit::Error>
       ;
        fn commit_native_dashboard_report(
            &mut self,
            _lease: native_dashboard_widget_edit::LeaseId,
            _workflow: &str,
            _title: &str,
        ) -> Result<String, native_dashboard_widget_edit::Error>;
        fn prepare_native_dashboard_pending_query(
            &mut self,
            _target: native_dashboard_widget_edit::PendingTarget,
        ) -> Result<
            native_dashboard_widget_edit::PreparedPendingQuery,
            native_dashboard_widget_edit::Error,
        >;
        fn commit_native_dashboard_pending_query(
            &mut self,
            _lease: native_dashboard_widget_edit::LeaseId,
            _title: &str,
            _sql: &str,
        ) -> Result<String, native_dashboard_widget_edit::Error>;
        fn prepare_native_dashboard_captured_query_add(
            &mut self,
            _board: &str,
        ) -> Result<native_dashboard_widget_edit::PreparedReport, native_dashboard_widget_edit::Error>
       ;
        fn commit_native_dashboard_captured_query_add(
            &mut self,
            _lease: native_dashboard_widget_edit::LeaseId,
            _source: &str,
            _title: &str,
        ) -> Result<String, native_dashboard_widget_edit::Error>;
    }

    desktop_fallback! {
        false;
        fn supports_native_dashboard_widget_title_edit(&self) -> bool;
        fn supports_retained_dashboard_presentation_edit(&self) -> bool;
        fn supports_native_dashboard_report_create(&self) -> bool;
        fn supports_native_dashboard_pending_query(&self) -> bool;
        fn supports_native_dashboard_captured_query_add(&self) -> bool;
        fn supports_native_dashboard_sql_add(&self) -> bool;
    }

    fn commit_retained_dashboard_presentation(
        &mut self,
        _lease: native_dashboard_widget_edit::LeaseId,
        _title: &str,
        _config: &ChartConfig,
        _display: native_dashboard_workflow_widget::ProjectionDisplay,
    ) -> Result<NativeDashboardQueryChartConfigOutcome, NativeDashboardQueryChartConfigUpdateError>
    {
        Err(NativeDashboardQueryChartConfigUpdateError::Unavailable)
    }

    fn release_native_dashboard_pending_query(
        &mut self,
        _lease: native_dashboard_widget_edit::LeaseId,
    ) {
    }

    fn release_native_dashboard_captured_query_add(
        &mut self,
        _lease: native_dashboard_widget_edit::LeaseId,
    ) {
    }

    fn release_native_dashboard_report(&mut self, _lease: native_dashboard_widget_edit::LeaseId) {}

    fn release_native_dashboard_widget_title(
        &mut self,
        _lease_id: native_dashboard_widget_edit::LeaseId,
    ) {
    }

    desktop_fallback! {
        Err(native_dashboard_sql_add::Error::Unsupported);
        fn prepare_native_dashboard_sql_add(
            &mut self,
            _board_id: &str,
        ) -> Result<native_dashboard_sql_add::Prepared, native_dashboard_sql_add::Error>;
        /// Advisory metadata for exactly this opening and current editor SQL.
        fn preview_native_dashboard_sql_add_columns(
            &self,
            _lease: &native_dashboard_sql_add::LeaseId,
            _database: &str,
            _sql: &str,
        ) -> Result<Vec<String>, native_dashboard_sql_add::Error>;
        fn save_native_dashboard_sql_add(
            &mut self,
            _request: native_dashboard_sql_add::Request,
        ) -> Result<String, native_dashboard_sql_add::Error>;
    }

    fn release_native_dashboard_sql_add(&mut self, _lease: &native_dashboard_sql_add::LeaseId) {}

    /// Save a widget through the host's dashboard use case (N13): a title
    /// and its query text. An empty title is refused at the port. The
    /// default answers the fixed error; the UI falls back to the memory
    /// port.
    fn save_dashboard_widget(&mut self, _title: &str, _query: &str) -> Result<u64, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }
}
