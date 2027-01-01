use super::*;
use datazen_ui_api::native_transfer_scope::SourceSelection;

fn table(source: &str, target: &str, enabled: bool, selected: bool) -> Table {
    Table {
        source_table: source.into(),
        target_table: target.into(),
        enabled,
        create_new: !enabled,
        columns: vec![("id".into(), "id".into())],
        target_type_overrides: Vec::new(),
        ddl_override: (!enabled).then(|| "reviewed DDL draft".into()),
        source_selection: SourceSelection {
            predicate: selected.then(|| {
                serde_json::from_str(
                    r#"{"filters":[{"column":"id","operator":"eq","value":9007199254740993}]}"#,
                )
                .unwrap()
            }),
            ..SourceSelection::default()
        },
    }
}

#[test]
fn profile_source_drafts_move_only_selected_scope_and_keep_table_identity_and_flags() {
    let mut tables = [
        table("z", "tz", false, true),
        table("a", "ta", true, false),
        table("b", "tb", true, true),
    ];
    let expected = tables.clone();
    let drafts = take_source_drafts(&mut tables);
    assert_eq!(
        drafts.keys().map(String::as_str).collect::<Vec<_>>(),
        ["b", "z"]
    );
    for (table, original) in tables.iter().zip(&expected) {
        assert_eq!(table.source_table, original.source_table);
        assert_eq!(table.target_table, original.target_table);
        assert_eq!(table.enabled, original.enabled);
        assert_eq!(table.create_new, original.create_new);
        assert_eq!(table.columns, original.columns);
        assert_eq!(table.ddl_override, original.ddl_override);
        assert!(!table.source_selection.has_selection());
        if original.source_selection.has_selection() {
            assert_eq!(
                drafts[&table.source_table].request().unwrap(),
                original.source_selection
            );
        }
    }
}
