use datazen_ui_api::ProgressSnapshot;
use rune::TextEdit;

crate::state_macros::state_with_defaults! {
    pub struct ToolsStore {
        pub export_format_index: u32,
        pub export_range: TextEdit = TextEdit::new(String::new()),
        pub export_job: Option<u64>,
        pub export_error: Option<String>,
        pub export_snapshot: Option<ProgressSnapshot>,
        pub import_step: u32,
        pub import_source: TextEdit = TextEdit::new(String::new()),
        pub import_target: TextEdit = TextEdit::new(String::new()),
        pub import_error: Option<String>,
        pub(crate) native_csv: crate::native_csv_state::NativeCsvState,
        pub(crate) backup_picker_open: bool,
        pub backup_job: Option<u64>,
        pub backup_snapshot: Option<ProgressSnapshot>,
        pub backup_error: Option<String>,
        pub(crate) native_transfer: crate::native_transfer_state::NativeTransferState,
        pub(crate) native_tools_backup_open: bool,
    }
}

impl ToolsStore {
    pub fn import_back(&mut self) {
        self.import_step = 0;
        self.import_error = None;
    }
}

#[cfg(test)]
mod tests {
    use super::ToolsStore;

    #[test]
    fn csv_ticket_owner_keeps_monotonic_identity_across_import_reset() {
        let mut tools = ToolsStore::default();
        let first = tools.next_csv_epoch();
        tools.import_source = rune::TextEdit::new("fixture.csv");
        tools.import_target = rune::TextEdit::new("fixture_table");
        tools.import_step = 3;
        tools.restart_csv_import();
        assert_eq!(tools.import_step, 0);
        assert!(tools.import_source.text.is_empty());
        assert!(tools.import_target.text.is_empty());
        assert_eq!(tools.next_csv_epoch(), first.wrapping_add(1));
    }
}
