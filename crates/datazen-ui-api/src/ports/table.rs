use super::*;

pub trait TablePort {
    desktop_fallback! {
        false;
        fn supports_native_table_toolbar(&self) -> bool;
        fn supports_native_column_stats(&self, _target: &NativeStructureTarget) -> bool;
        fn supports_bound_table_read_preview(&self, _target: &NativeStructureTarget) -> bool;
        fn begin_native_table_time_display(
            &mut self,
            _request: native_table_time_display::Candidate,
        ) -> bool;
        fn accept_native_table_time_display(&mut self, _ack: native_table_time_display::Ack) -> bool;
        fn supports_native_cell_preview(&self) -> bool;
        fn supports_native_table_transactions(&self) -> bool;
        fn supports_native_binary_cell_write(&self) -> bool;
    }

    desktop_fallback! {
        None;
        fn begin_native_table_ai_filter(
            &mut self,
            _target: NativeStructureTarget,
            _prompt: String,
            _language: BuiltinLanguage,
        ) -> Option<std::sync::mpsc::Receiver<Result<Vec<FilterCondition>, String>>>;
        fn begin_native_named_views(
            &mut self,
            _target: NativeStructureTarget,
            _request: native_table_toolbar::NamedViewRequest,
        ) -> Option<std::sync::mpsc::Receiver<Result<native_table_toolbar::NamedViewReply, String>>>
       ;
        fn native_table_time_display_context(&self) -> Option<native_table_time_display::Context>;
        fn take_native_foreign_key_actions(
            &mut self,
            _request: &NativeForeignKeyActionsRequest,
        ) -> Option<Vec<NativeForeignKeyActions>>;
    }

    fn retire_native_table_time_display(
        &mut self,
        _request: &native_table_time_display::Candidate,
    ) {
    }

    fn read_table_page(
        &mut self,
        _table: &str,
        _page: u32,
        _page_size: u32,
        _sort: Option<&ColumnSort>,
        _filter: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }

    fn commit_cells(
        &mut self,
        _table: &str,
        _edits: &[(u32, String, String)],
    ) -> Result<u32, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }

    fn read_native_binary_cell_file(&self, _path: &std::path::Path) -> Result<Vec<u8>, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }
}
