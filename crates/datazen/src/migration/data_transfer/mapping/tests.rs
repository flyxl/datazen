use super::*;
use datazen_driver_api::ColumnSchema;

fn table(name: &str) -> TableInfo {
    TableInfo {
        name: name.into(),
        schema: None,
        table_type: TableType::Table,
        row_count: None,
    }
}

fn schema(cols: &[(&str, &str)]) -> TableSchema {
    TableSchema {
        table_name: "t".into(),
        columns: cols
            .iter()
            .map(|(n, ty)| ColumnSchema {
                name: n.to_string(),
                data_type: ty.to_string(),
                nullable: true,
                default_value: None,
                comment: None,
                is_primary_key: false,
                is_auto_increment: false,
            })
            .collect(),
        primary_keys: vec![],
        indexes: vec![],
        foreign_keys: vec![],
        check_constraints: vec![],
        table_options: Default::default(),
    }
}

#[test]
fn auto_map_columns_by_name() {
    let src = schema(&[("id", "int"), ("name", "text"), ("extra", "text")]);
    let tgt = schema(&[("id", "int"), ("name", "varchar")]);
    let maps = auto_map_columns(&src, &tgt);
    assert_eq!(maps.len(), 2);
    assert!(maps.iter().any(|m| m.source_column == "id"));
    assert!(maps.iter().any(|m| m.source_column == "name"));
    assert!(!maps.iter().any(|m| m.source_column == "extra"));
}

#[test]
fn effective_mappings_match_by_name() {
    let src = vec![table("users"), table("orders")];
    let tgt = vec![table("users")];
    let maps = effective_table_mappings(&src, &tgt, &[], TransferMode::Data);
    assert_eq!(maps.len(), 2);
    assert!(maps.iter().any(|m| m.source_table == "users" && m.enabled));
    assert!(maps
        .iter()
        .any(|m| m.source_table == "orders" && !m.enabled));
}

#[test]
fn structure_mode_marks_missing_target_as_create_new() {
    let src = vec![table("new_table")];
    let tgt: Vec<TableInfo> = vec![];
    let maps = effective_table_mappings(&src, &tgt, &[], TransferMode::StructureAndData);
    assert_eq!(maps.len(), 1);
    assert!(maps[0].create_new);
    assert!(!maps[0].enabled);
    // D-1: the target name is the user's to give, so it must arrive empty.
    // A pre-fill of the source name was indistinguishable on the wire from
    // a name the user actually typed.
    assert_eq!(maps[0].target_table, "");
    assert_ne!(maps[0].target_table, maps[0].source_table);
}

#[test]
fn disabled_create_new_rows_keep_all_source_columns_for_explicit_selection() {
    let src = vec![table("new_table")];
    let source_schema = schema(&[("id", "bigint"), ("active", "tinyint(1)")]);
    let mut source_schemas = HashMap::new();
    source_schemas.insert("new_table".into(), source_schema);

    let results = inspect_tables(
        &src,
        &[],
        &[],
        &source_schemas,
        &HashMap::new(),
        TransferMode::Structure,
        &HashMap::new(),
    );

    assert_eq!(results.len(), 1);
    assert_eq!(results[0].status, TableMappingStatus::Disabled);
    assert!(results[0].create_new);
    assert!(!results[0].enabled);
    // D-1: `inspect_tables` propagates `target_table` verbatim from the
    // effective mapping, so the empty name has to survive the whole way out
    // to the inspect result the frontend renders and gates on.
    assert_eq!(results[0].target_table, "");
    assert_ne!(results[0].target_table, results[0].source_table);
    assert_eq!(
        results[0]
            .column_mappings
            .iter()
            .map(|mapping| mapping.source_column.as_str())
            .collect::<Vec<_>>(),
        vec!["id", "active"]
    );
}

#[test]
fn inspect_results_retain_native_types_for_existing_target_columns() {
    let source_tables = vec![table("payments")];
    let target_tables = vec![table("payments")];
    let source_schemas =
        HashMap::from([("payments".into(), schema(&[("amount", "numeric(18,4)")]))]);
    let target_schemas =
        HashMap::from([("payments".into(), schema(&[("amount", "decimal(12,2)")]))]);

    let results = inspect_tables(
        &source_tables,
        &target_tables,
        &[],
        &source_schemas,
        &target_schemas,
        TransferMode::Data,
        &HashMap::new(),
    );

    assert_eq!(
        results[0]
            .target_column_types
            .get("amount")
            .map(|column| column.native_type.as_str()),
        Some("decimal(12,2)")
    );
}

fn enabled_mapping(source_table: &str, target_table: &str) -> TableMapping {
    TableMapping {
        source_table: source_table.into(),
        target_table: target_table.into(),
        create_new: false,
        enabled: true,
        ..TableMapping::auto(source_table)
    }
}

#[test]
fn the_target_catalog_decides_whether_a_named_mapping_resolves() {
    let source_tables = vec![table("users")];
    let target_tables = vec![table("users")];
    let source_schemas = HashMap::from([("users".into(), schema(&[("id", "bigint")]))]);
    let target_schemas = HashMap::from([(
        "users".into(),
        schema(&[("id", "bigint"), ("name", "varchar")]),
    )]);
    let mappings = vec![enabled_mapping("users", "users")];

    let resolved = inspect_tables(
        &source_tables,
        &target_tables,
        &mappings,
        &source_schemas,
        &target_schemas,
        TransferMode::Data,
        &HashMap::new(),
    );
    let unresolved = inspect_tables(
        &source_tables,
        &[],
        &mappings,
        &source_schemas,
        &target_schemas,
        TransferMode::Data,
        &HashMap::new(),
    );

    // The catalog is the difference between these two verdicts, not a
    // decoration: the same mapping against a populated catalog matches and
    // reports the target's own columns, and against an empty catalog it
    // cannot resolve at all.
    assert_eq!(resolved[0].status, TableMappingStatus::Matched);
    assert_eq!(
        resolved[0].target_columns,
        vec!["id".to_string(), "name".to_string()]
    );
    assert_eq!(unresolved[0].status, TableMappingStatus::Incompatible);
    assert!(unresolved[0]
        .incompatible_reason
        .as_deref()
        .is_some_and(|reason| reason.contains("users")));
}

#[test]
fn an_unknown_target_name_is_reported_rather_than_replaced_by_the_source_name() {
    let source_tables = vec![table("users")];
    let target_tables = vec![table("users"), table("orders")];
    let source_schemas = HashMap::from([("users".into(), schema(&[("id", "bigint")]))]);
    let target_schemas = HashMap::from([("users".into(), schema(&[("id", "bigint")]))]);
    let mappings = vec![enabled_mapping("users", "ghost")];

    let results = inspect_tables(
        &source_tables,
        &target_tables,
        &mappings,
        &source_schemas,
        &target_schemas,
        TransferMode::Data,
        &HashMap::new(),
    );

    // A target name the catalog does not contain is reported as the user's
    // error, with the offending name intact. It is never quietly swapped
    // for the source name, because a silently substituted name would copy
    // into a table the user never asked for.
    assert_eq!(results[0].status, TableMappingStatus::Incompatible);
    assert_eq!(results[0].target_table, "ghost");
    assert_ne!(results[0].target_table, results[0].source_table);
    assert!(results[0]
        .incompatible_reason
        .as_deref()
        .is_some_and(|reason| reason.contains("ghost")));
}

#[test]
fn a_create_new_row_reports_the_same_thing_with_and_without_a_target_catalog() {
    let source_tables = vec![table("users")];
    let source_schemas = HashMap::from([("users".into(), schema(&[("id", "bigint")]))]);
    let target_schemas = HashMap::from([("users".into(), schema(&[("id", "bigint")]))]);
    // The shape a file destination produces: the target name is carried
    // through, and the row is marked as a creation.
    let mappings = vec![TableMapping {
        create_new: true,
        ..TableMapping::auto("users")
    }];

    let without_catalog = inspect_tables(
        &source_tables,
        &[],
        &mappings,
        &source_schemas,
        &target_schemas,
        TransferMode::Data,
        &HashMap::new(),
    );
    let with_catalog = inspect_tables(
        &source_tables,
        &[table("users"), table("orders")],
        &mappings,
        &source_schemas,
        &target_schemas,
        TransferMode::Data,
        &HashMap::new(),
    );

    // A row that creates its target resolves before any catalog lookup, so
    // handing this caller an empty target list changes nothing it can
    // observe about that row. Callers with no live target catalog may pass
    // an empty list without losing information. A populated catalog still
    // contributes its own additional rows; only the mapped row is pinned.
    assert_eq!(without_catalog[0].status, TableMappingStatus::CreateNew);
    let created_with_catalog = with_catalog
        .iter()
        .find(|result| result.source_table == "users")
        .expect("the mapped row must still be present");
    assert_eq!(&without_catalog[0], created_with_catalog);
}
