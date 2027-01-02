use super::FkBreadcrumb;
use crate::types::TableView;
pub use crate::workspace_state::table_drafts::ActiveTable;
use datazen_ui_api::ColumnSort;

#[derive(Default)]
pub struct TableStore {
    pub active: ActiveTable,
    pub(crate) table_drafts: crate::workspace_state::table_drafts::TableDrafts,
    pub(crate) table_page_sizes:
        std::collections::BTreeMap<u32, (crate::workspace_state::TablePageSizeOwner, u32)>,
    pub(crate) table_page_size_picker: Option<(u32, u32, u32)>,
    pub(crate) table_page_size_read: Option<(crate::workspace_state::TablePageSizeOwner, u32, u32)>,
    pub(crate) table_page_size_retry: Option<(crate::workspace_state::TablePageSizeOwner, u32)>,
    pub(crate) time_display_read: crate::workspace_state::time_display::TimeDisplayRead,
    pub(crate) table_page_size_offer: Option<(crate::workspace_state::TablePageSizeOwner, u32)>,
    pub(crate) manual_table_sorts: std::collections::BTreeMap<u32, ColumnSort>,
    pub(crate) table_detail: crate::data_grid::detail::TableDetail,
    pub(crate) table_freeze: crate::data_grid::freeze::TableFreeze,
    pub(crate) table_binary_load: crate::data_grid::binary_load::State,
    pub(crate) table_date_picker: crate::data_grid::date_picker::State,
    pub(crate) column_stats: crate::data_grid::native_column_stats::GridColumnStats,
    pub(crate) column_presentation:
        crate::data_grid::native_column_presentation::GridColumnPresentation,
    pub(crate) table_field_filter: crate::data_grid::field_filter::TableFieldFilter,
    pub(crate) filter_sql_request_id: u64,
    pub read_generation: u32,
    pub table_loading: Option<u32>,
    pub(crate) table_read_error: Option<String>,
    pub(crate) native_grid_export: crate::data_grid::native_export::NativeGridExport,
    pub(crate) table_next_probe: Option<crate::workspace_state::TableNextProbe>,
    pub commit_loading: Option<u32>,
    pub(crate) edit_preview: crate::native_edit_preview::NativeEditPreview,
    pub(crate) native_table_transactions:
        crate::native_table_transactions::NativeTableTransactionState,
    pub table_view: TableView,
    pub inbound_refs: Option<Vec<datazen_ui_api::InboundRef>>,
    pub fk_error: Option<String>,
    pub fk_breadcrumbs: Vec<FkBreadcrumb>,
    pub inbound_generation: u32,
    pub inbound_loading: Option<u32>,
    pub(crate) bound_table_tabs:
        std::collections::BTreeMap<u32, datazen_ui_api::NativeStructureTarget>,
    pub(crate) bound_value_filters:
        std::collections::BTreeMap<u32, datazen_ui_api::native_navigator_objects::ValuePredicate>,
    pub(crate) table_csv_import: crate::views::native_table_import::TableImport,
}

impl TableStore {
    pub(crate) fn forget_tab(&mut self, id: u32) {
        self.table_drafts.forget(id);
        self.bound_table_tabs.remove(&id);
        self.bound_value_filters.remove(&id);
        self.manual_table_sorts.remove(&id);
        self.table_page_sizes.remove(&id);
        self.table_freeze.drop_tab(id);
        self.table_field_filter.drop_tab(id);
    }
}
