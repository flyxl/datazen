use super::results::WidgetBarsState;
use rune::TextEdit;

crate::state_macros::state_with_defaults! {
    pub struct DashboardStore {
        pub widget_bars_generation: u32,
        pub(crate) native_legacy_report_runs:
            crate::views::dashboard::native_legacy_report::LegacyReportRuns,
        pub(crate) native_dashboard_selection: crate::views::dashboard::native_selected::Selection,
        pub widget_bars: std::collections::BTreeMap<u64, WidgetBarsState>,
        pub widget_title: TextEdit = TextEdit::new(String::new()),
        pub widget_query: TextEdit = TextEdit::new(String::new()),
        pub widget_error: Option<String>,
        pub(crate) dashboard_create_error: Option<String>,
        pub(crate) dashboard_report_open: bool,
        pub(crate) stock_sql_prepare_failed: bool,
        pub(crate) basic_dashboard_sql_draft:
            Option<crate::views::dashboard::native_basic_sql_draft::Draft>,
        pub(crate) dashboard_sql_add: Option<crate::views::dashboard::native_stock_create::Draft>,
    }
}
