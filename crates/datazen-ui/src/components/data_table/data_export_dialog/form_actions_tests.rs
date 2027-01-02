use super::*;

#[test]
fn selector_actions_keep_menus_exclusive_and_open_reset_preserves_format() {
    let mut form = DataExportVm::default();
    form.toggle_scope_menu();
    assert!(form.scope_open && !form.format_open);
    form.toggle_format_menu();
    assert!(!form.scope_open && form.format_open);
    form.pick_format(DataFormat::Json);
    assert_eq!(form.format, DataFormat::Json);
    assert!(!form.format_open);
    form.toggle_scope_menu();
    form.pick_scope(ExportScope::Selected);
    assert_eq!(form.scope, ExportScope::Selected);
    assert!(!form.scope_open);
    form.toggle_format_menu();
    form.initial_scope = Some(ExportScope::CurrentPage);
    form.reset_on_open();
    assert_eq!(form.scope, ExportScope::CurrentPage);
    assert_eq!(form.format, DataFormat::Json);
    assert!(!form.scope_open && !form.format_open);
}

#[test]
fn picker_actions_preserve_unique_raw_slots_for_duplicate_aliases() {
    let mut form = DataExportVm {
        columns: vec![
            DataExportColumn::new("alias").with_picker_identity("query-slot-0".into(), 1),
            DataExportColumn::new("alias").with_picker_identity("query-slot-1".into(), 2),
            DataExportColumn::new(""),
        ],
        ..Default::default()
    };
    form.reset_on_open();
    assert_eq!(form.selected_column_indices(), [0, 1, 2]);
    assert!(form.is_column_selected("query-slot-0"));
    assert!(form.is_column_selected("query-slot-1"));
    assert!(!form.is_column_selected("alias"));
    form.toggle_column("query-slot-0".into());
    assert_eq!(form.selected_column_indices(), [1, 2]);
    assert_eq!(form.selected_column_names(), ["alias", ""]);
    form.toggle_column("query-slot-0".into());
    assert_eq!(form.selected_column_indices(), [0, 1, 2]);
    form.selected_cols.clear();
    assert!(form.selected_column_indices().is_empty());
    form.select_all_columns();
    assert_eq!(form.selected_column_indices(), [0, 1, 2]);
    assert_eq!(form.selected_cols, ["query-slot-0", "query-slot-1", ""]);
}

#[test]
fn verified_update_requires_all_selected_key_columns_and_a_set_column() {
    let mut form = DataExportVm {
        open: true,
        verified_sql_update_available: true,
        primary_key_columns: vec!["tenant".into(), "seq".into()],
        columns: vec![
            DataExportColumn::new("tenant"),
            DataExportColumn::new("seq"),
            DataExportColumn::new("payload"),
        ],
        rows_len: 1,
        format: DataFormat::SqlUpdate,
        ..Default::default()
    };
    form.select_all_columns();
    assert!(!form.export_disabled());
    form.is_desktop = false;
    form.scope = ExportScope::EntireTable;
    form.db_session_id = Some("fixture".into());
    form.table_name = "fixture".into();
    assert_eq!(form.settled_format(), DataFormat::Csv);
    assert!(
        form.export_disabled(),
        "unavailable SQL UPDATE must never dispatch as CSV"
    );
    form.is_desktop = true;
    form.scope = ExportScope::CurrentPage;
    form.toggle_column("seq".into());
    assert!(form.export_disabled());
    form.toggle_column("seq".into());
    assert!(!form.export_disabled());
    form.toggle_column("payload".into());
    assert!(form.export_disabled());
    form.toggle_column("payload".into());
    form.verified_sql_update_available = false;
    assert!(form.export_disabled());
}
