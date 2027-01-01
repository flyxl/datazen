use super::*;
use datazen_driver_api::{ForeignKeyDeferrability, ForeignKeyInfo};

fn endpoint(schema: Option<&str>) -> Endpoint {
    Endpoint {
        db_session_id: "target-session".into(),
        database: "target-db".into(),
        schema: schema.map(str::to_string),
    }
}

fn plan(source: &str, target: &str) -> WritePlanItem {
    WritePlanItem {
        source_table: source.into(),
        target_table: target.into(),
        write_mode: WriteMode::Insert,
        mapped_columns: Vec::new(),
        estimated_rows: None,
        preamble: Vec::new(),
        source_filter_preview: None,
        recordset_preview: None,
    }
}

fn schema(table: &str, foreign_keys: Vec<ForeignKeyInfo>) -> TableSchema {
    TableSchema {
        table_name: table.into(),
        columns: Vec::new(),
        primary_keys: Vec::new(),
        indexes: Vec::new(),
        foreign_keys,
        check_constraints: Vec::new(),
        table_options: Default::default(),
    }
}

fn fk(reference: &str) -> ForeignKeyInfo {
    ForeignKeyInfo {
        name: "fk_test".into(),
        columns: vec!["parent_id".into()],
        referenced_table: reference.into(),
        referenced_columns: vec!["id".into()],
        on_update: "NO ACTION".into(),
        on_delete: "NO ACTION".into(),
        deferrability: ForeignKeyDeferrability::NotDeferrable,
    }
}

fn relation(name: &str, schema: Option<&str>) -> TableInfo {
    TableInfo {
        name: name.into(),
        schema: schema.map(str::to_string),
        table_type: TableType::Table,
        row_count: None,
    }
}

#[test]
fn selected_tables_order_parent_before_child_and_allow_partial_selection() {
    let write_plans = vec![plan("child", "child"), plan("parent", "parent")];
    let target_schemas = HashMap::from([
        ("child".into(), schema("child", vec![fk("public.parent")])),
        ("parent".into(), schema("parent", vec![])),
    ]);
    let dependencies = capture_target_fk_dependencies(
        &write_plans,
        &target_schemas,
        &[
            relation("child", Some("public")),
            relation("parent", Some("public")),
        ],
        &endpoint(None),
    );
    let ordered = order_selected_tables(
        &["child".into(), "parent".into()],
        &dependencies,
        WriteMode::Insert,
    )
    .unwrap();

    assert_eq!(ordered, ["parent", "child"]);
    assert_eq!(
        order_selected_tables(&["child".into()], &dependencies, WriteMode::Insert).unwrap(),
        ["child"]
    );
}

#[test]
fn selected_foreign_key_cycles_fail_before_execution_even_if_deferrable() {
    let dependencies = vec![
        TargetTableDependency::ParentBeforeChild {
            parent_source_table: "a".into(),
            child_source_table: "b".into(),
        },
        TargetTableDependency::ParentBeforeChild {
            parent_source_table: "b".into(),
            child_source_table: "a".into(),
        },
    ];

    let error =
        order_selected_tables(&["a".into(), "b".into()], &dependencies, WriteMode::Insert)
            .unwrap_err();

    assert!(error.to_string().contains("foreign-key dependency cycle"));
    assert!(error.to_string().contains("commits each table separately"));
}

#[test]
fn ambiguous_foreign_key_namespace_is_rejected_only_if_child_is_selected() {
    let write_plans = vec![plan("child", "child"), plan("parent", "parent")];
    let target_schemas = HashMap::from([
        ("child".into(), schema("child", vec![fk("public.parent")])),
        ("parent".into(), schema("parent", vec![])),
    ]);
    let dependencies = capture_target_fk_dependencies(
        &write_plans,
        &target_schemas,
        &[relation("child", Some("public"))],
        &endpoint(None),
    );

    assert!(
        order_selected_tables(&["parent".into()], &dependencies, WriteMode::Insert).is_ok()
    );
    let error = order_selected_tables(
        &["child".into(), "parent".into()],
        &dependencies,
        WriteMode::Insert,
    )
    .unwrap_err();
    assert!(error
        .to_string()
        .contains("cannot be matched unambiguously"));
}

#[test]
fn destructive_write_modes_reject_selected_fk_dependencies_before_writes() {
    let dependencies = vec![TargetTableDependency::ParentBeforeChild {
        parent_source_table: "parent".into(),
        child_source_table: "child".into(),
    }];

    let error = order_selected_tables(
        &["parent".into(), "child".into()],
        &dependencies,
        WriteMode::TruncateInsert,
    )
    .unwrap_err();

    assert!(error.to_string().contains("cannot safely interleave"));
}
