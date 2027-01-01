use super::*;

pub trait TablePort {
    desktop_fallback! {
        false;
        fn supports_native_table_toolbar(&self) -> bool;
        fn supports_native_column_stats(&self, _target: &NativeStructureTarget) -> bool;
        /// A metadata-only preview for this exact bound relation, not a write,
        /// raw predicate, or general table-toolbar capability.
        fn supports_bound_table_read_preview(&self, _target: &NativeStructureTarget) -> bool;
        /// True only if the exact specialized request was queued. False promises
        /// nothing was sent; there is no automatic ordinary refresh fallback.
        fn begin_native_table_time_display(
            &mut self,
            _request: native_table_time_display::Candidate,
        ) -> bool;
        /// Enqueue a once-only exact acknowledgment of a privately staged page.
        /// This is not commit success. False means nothing was enqueued; true
        /// requires a matching NativeTableTimeDisplayCommitted delivery. The
        /// host must retain the prior page owner for Export if the UI retires
        /// this request without publishing the confirmed page.
        fn accept_native_table_time_display(&mut self, _ack: native_table_time_display::Ack) -> bool;
        /// Whether this adapter can request precise runtime query cancellation.
        fn supports_native_cell_preview(&self) -> bool;
        /// Whether the host runs table reads, writes and manual transaction
        /// controls through one persistent runtime session.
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
        /// Cheap, affirmative snapshot of the currently verified SQLite attachment
        /// and committed canonical preference. No I/O, draft or implicit enabling.
        fn native_table_time_display_context(&self) -> Option<native_table_time_display::Context>;
        /// Completed jobs since the last call, oldest first. The default answers
        /// nothing.
        /// Consume once, from the most recent poll, alongside the matching
        /// successful StructureRead. Adapters without this metadata do nothing.
        fn take_native_foreign_key_actions(
            &mut self,
            _request: &NativeForeignKeyActionsRequest,
        ) -> Option<Vec<NativeForeignKeyActions>>;
    }

    /// Withdraw the exact specialized request without acknowledging its page
    /// or changing another request, ordinary table data, or its export receipt.
    fn retire_native_table_time_display(
        &mut self,
        _request: &native_table_time_display::Candidate,
    ) {
    }

    /// A legacy synchronous table read. Hosts that only accept jobs decline it.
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

    /// A legacy synchronous write. Hosts that only accept jobs decline it.
    /// One edit is (row, column name, new value).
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
