use super::*;

pub trait DashboardQueryPort {
    desktop_fallback! {
        false;
        /// Whether this receipt names a supported, completed native query result.
        fn can_attach_native_query_dashboard(&self, _source: &NativeQueryArtifact) -> bool;
        /// Authorize a display-only switch for one already-retained Query result.
        /// Does not read a result or history record, refresh, or persist a preference.
        fn native_dashboard_query_view_is_current(
            &self,
            _board: &str,
            _widget: &str,
            _workflow: &str,
            _scope: &NativeDashboardQueryRunScope,
            _revision: &NativeDashboardQueryChartConfigRevision,
        ) -> bool;
        fn native_dashboard_bar_alert_fired(&self, _id: u64, _generation: u32) -> bool;
        /// The Basic SQL drawer is available only when its real guarded save is supported.
        fn supports_native_basic_dashboard_sql_draft(&self, _board: &str) -> bool;
        fn supports_selected_native_basic_dashboard_sql_draft(&self, _board: &str) -> bool;
        fn select_native_basic_dashboard_sql_database(
            &mut self,
            _lease: &native_dashboard_widget_edit::LeaseId,
            _database: &str,
        ) -> bool;
        fn native_basic_dashboard_sql_draft_current(
            &self,
            _lease: &native_dashboard_widget_edit::LeaseId,
        ) -> bool;
    }

    fn bind_native_query_dashboard(
        &mut self,
        _target: NativeWorkflowDashboardTarget,
        _source: &NativeQueryArtifact,
        _title: &str,
        _config: ChartConfig,
    ) -> Result<NativeWorkflowDashboardBinding, NativeWorkflowDashboardBindError> {
        Err(NativeWorkflowDashboardBindError::Unsupported)
    }

    desktop_fallback! {
        Err(NativeDashboardQueryChartConfigUpdateError::Unavailable);
        fn update_native_dashboard_query_view(
            &mut self,
            _request: NativeDashboardQueryViewUpdate,
        ) -> Result<NativeDashboardQueryChartConfigOutcome, NativeDashboardQueryChartConfigUpdateError>;
        fn update_native_dashboard_query_chart_config(
            &mut self,
            _request: NativeDashboardQueryChartConfigUpdate,
        ) -> Result<NativeDashboardQueryChartConfigOutcome, NativeDashboardQueryChartConfigUpdateError>;
    }

    /// Read only. Adapters without an exact persisted terminal projection
    /// return Unknown rather than presenting a cached success as current.
    fn native_dashboard_query_view_state(
        &self,
        _board: &str,
        _widget: &str,
        _workflow: &str,
        _scope: &NativeDashboardQueryRunScope,
        _revision: &NativeDashboardQueryChartConfigRevision,
    ) -> NativeDashboardQueryViewState {
        NativeDashboardQueryViewState::Unknown
    }

    desktop_fallback! {
        None;
        fn native_dashboard_query_run_scope(
            &self,
            _board: &str,
            _widget: &str,
            _workflow: &str,
        ) -> Option<NativeDashboardQueryRunScope>;
        fn native_basic_dashboard_sql_databases(
            &self,
            _lease: &native_dashboard_widget_edit::LeaseId,
        ) -> Option<native_dashboard_sql_add::DatabaseOptions>;
    }

    desktop_fallback! {
        Err(NativeDashboardCaptureError::Unavailable);
        fn read_native_dashboard_query_run_index(
            &self,
            _scope: &NativeDashboardQueryRunScope,
        ) -> Result<Vec<NativeDashboardQueryRunSummary>, NativeDashboardCaptureError>;
        fn read_native_dashboard_query_run_detail(
            &self,
            _scope: &NativeDashboardQueryRunScope,
            _run: &str,
        ) -> Result<NativeDashboardQueryRunDetail, NativeDashboardCaptureError>;
        fn read_native_dashboard_query_chart(
            &self,
            _board_id: &str,
            _widget_id: &str,
            _workflow_id: &str,
        ) -> Result<std::sync::Arc<NativeDashboardQueryChart>, NativeDashboardCaptureError>;
        /// Read a retained exact original run for one persisted widget. This
        /// does not execute or substitute a newer workflow result.
        fn read_native_dashboard_capture(
            &self,
            _board_id: &str,
            _widget_id: &str,
            _workflow_id: &str,
            _run_id: &str,
        ) -> Result<dashboard_types::NativeWorkflowDashboardTable, NativeDashboardCaptureError>;
    }

    /// Non-mutating preflight for exactly one opening and live SQL session.
    fn save_native_basic_dashboard_sql_draft(
        &mut self,
        _lease: &native_dashboard_widget_edit::LeaseId,
        _title: &str,
        _query: &str,
    ) -> Result<u64, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }

    fn prepare_native_basic_dashboard_sql_draft(
        &mut self,
        _board: &str,
    ) -> Result<native_dashboard_widget_edit::LeaseId, native_dashboard_widget_edit::Error> {
        Err(native_dashboard_widget_edit::Error::Unsupported)
    }

    fn cancel_native_basic_dashboard_sql_draft(
        &mut self,
        _lease: &native_dashboard_widget_edit::LeaseId,
    ) {
    }
}
