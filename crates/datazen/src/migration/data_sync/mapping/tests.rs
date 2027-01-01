use datazen_driver_api::{ColumnSchema, TableSchema};

use super::*;

fn table_info(name: &str, table_type: TableType) -> TableInfo {
    TableInfo {
        name: name.into(),
        schema: None,
        table_type,
        row_count: None,
    }
}

fn col(name: &str, ty: &str, pk: bool) -> ColumnSchema {
    ColumnSchema {
        name: name.into(),
        data_type: ty.into(),
        nullable: !pk,
        default_value: None,
        comment: None,
        is_primary_key: pk,
        is_auto_increment: pk,
    }
}

fn schema(name: &str, cols: Vec<ColumnSchema>) -> TableSchema {
    let pks: Vec<String> = cols
        .iter()
        .filter(|c| c.is_primary_key)
        .map(|c| c.name.clone())
        .collect();
    TableSchema {
        table_name: name.into(),
        columns: cols,
        primary_keys: pks,
        indexes: vec![],
        foreign_keys: vec![],
        check_constraints: vec![],
        table_options: Default::default(),
    }
}

fn users() -> TableSchema {
    schema(
        "users",
        vec![col("id", "INT", true), col("n", "INT", false)],
    )
}

#[test]
fn auto_maps_same_name_and_marks_unmapped() {
    let source = vec![
        table_info("users", TableType::Table),
        table_info("only_src", TableType::Table),
        table_info("v", TableType::View),
    ];
    let target = vec![
        table_info("users", TableType::Table),
        table_info("only_tgt", TableType::Table),
    ];
    let mut schemas_src = HashMap::new();
    schemas_src.insert("users".into(), users());
    let mut schemas_tgt = HashMap::new();
    schemas_tgt.insert("users".into(), users());
    let results = classify_tables("mysql", &source, &target, &[], &schemas_src, &schemas_tgt);
    assert!(results
        .iter()
        .any(|r| { r.status == TableMappingStatus::Matched && r.source_table == "users" }));
    assert!(results.iter().any(
        |r| r.status == TableMappingStatus::UnmappedSource && r.source_table == "only_src"
    ));
    assert!(results.iter().any(
        |r| r.status == TableMappingStatus::UnmappedTarget && r.target_table == "only_tgt"
    ));
    assert!(!results.iter().any(|r| r.source_table == "v"));
}

#[test]
fn disabled_mapping_skips_gate() {
    let mut mapping = TableMapping::auto("users");
    mapping.enabled = false;
    let source = vec![table_info("users", TableType::Table)];
    let target = vec![table_info("users", TableType::Table)];
    let results = classify_tables(
        "mysql",
        &source,
        &target,
        &[mapping],
        &HashMap::new(),
        &HashMap::new(),
    );
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].status, TableMappingStatus::Disabled);
}

#[test]
fn renamed_mapping_still_requires_identical_structure() {
    let mapping = TableMapping::mapped("customers", "clients");
    let source = vec![table_info("customers", TableType::Table)];
    let target = vec![table_info("clients", TableType::Table)];
    let mut src_s = HashMap::new();
    src_s.insert(
        "customers".into(),
        schema(
            "customers",
            vec![col("id", "INT", true), col("n", "INT", false)],
        ),
    );
    let mut tgt_s = HashMap::new();
    tgt_s.insert(
        "clients".into(),
        schema(
            "clients",
            vec![col("id", "INT", true), col("n", "INT", false)],
        ),
    );
    let results = classify_tables("mysql", &source, &target, &[mapping], &src_s, &tgt_s);
    assert_eq!(results[0].status, TableMappingStatus::Matched);
    assert_eq!(results[0].target_table, "clients");
}

#[test]
fn missing_table_or_schema_or_view_is_incompatible() {
    let source = vec![table_info("users", TableType::Table)];
    let target = vec![table_info("users", TableType::View)];
    let results = classify_tables(
        "mysql",
        &source,
        &target,
        &[TableMapping::auto("users")],
        &HashMap::new(),
        &HashMap::new(),
    );
    assert_eq!(results[0].status, TableMappingStatus::Incompatible);

    let results = classify_tables(
        "mysql",
        &source,
        &[],
        &[TableMapping::auto("users")],
        &HashMap::new(),
        &HashMap::new(),
    );
    assert!(results[0]
        .incompatible_reason
        .as_deref()
        .unwrap()
        .contains("target table"));

    let results = classify_tables(
        "mysql",
        &[],
        &target,
        &[TableMapping::auto("ghost")],
        &HashMap::new(),
        &HashMap::new(),
    );
    assert!(results[0]
        .incompatible_reason
        .as_deref()
        .unwrap()
        .contains("source table"));
}

#[test]
fn structure_mismatch_after_rename_is_incompatible() {
    let mapping = TableMapping::mapped("a", "b");
    let source = vec![table_info("a", TableType::Table)];
    let target = vec![table_info("b", TableType::Table)];
    let mut src_s = HashMap::new();
    src_s.insert("a".into(), schema("a", vec![col("id", "INT", true)]));
    let mut tgt_s = HashMap::new();
    tgt_s.insert(
        "b".into(),
        schema(
            "b",
            vec![col("id", "INT", true), col("extra", "INT", false)],
        ),
    );
    let results = classify_tables("mysql", &source, &target, &[mapping], &src_s, &tgt_s);
    assert_eq!(results[0].status, TableMappingStatus::Incompatible);
    assert!(results[0]
        .incompatible_reason
        .as_deref()
        .unwrap()
        .contains("extra"));
}

#[test]
fn missing_schema_payload_is_incompatible() {
    let source = vec![table_info("users", TableType::Table)];
    let target = vec![table_info("users", TableType::Table)];
    let mut src_s = HashMap::new();
    src_s.insert("users".into(), users());
    let results = classify_tables(
        "mysql",
        &source,
        &target,
        &[TableMapping::auto("users")],
        &src_s,
        &HashMap::new(),
    );
    assert!(results[0]
        .incompatible_reason
        .as_deref()
        .unwrap()
        .contains("target schema"));
    let results = classify_tables(
        "mysql",
        &source,
        &target,
        &[TableMapping::auto("users")],
        &HashMap::new(),
        &src_s,
    );
    assert!(results[0]
        .incompatible_reason
        .as_deref()
        .unwrap()
        .contains("source schema"));
}

#[test]
fn explicit_mappings_preserve_order_and_do_not_append_unmapped_catalog_rows() {
    use crate::migration::data_sync::filter::{SyncFilterLogic, SyncSourceFilter};
    use crate::migration::data_sync::model::ColumnMapping;
    use datazen_driver_api::filters::{FilterCondition, FilterOperator};
    use datazen_driver_api::Value;

    let source = vec![
        table_info("customers", TableType::Table),
        table_info("source_only", TableType::Table),
    ];
    let target = vec![
        table_info("clients", TableType::Table),
        table_info("target_only", TableType::Table),
    ];
    let mut renamed = TableMapping::mapped("customers", "clients");
    renamed.matching_columns.push(ColumnMapping {
        source_column: "id".into(),
        target_column: "id".into(),
    });
    renamed.source_filter = Some(
        SyncSourceFilter::new(
            vec![FilterCondition {
                column: "id".into(),
                operator: FilterOperator::Gt,
                value: Value::Integer(9007199254740993),
                connector: None,
            }],
            SyncFilterLogic::And,
        )
        .unwrap(),
    );
    let mut disabled = TableMapping::mapped("unknown_source", "unknown_target");
    disabled.enabled = false;
    let missing = TableMapping::mapped("missing", "clients");
    let mappings = [disabled, renamed.clone(), missing, renamed];
    let before = serde_json::to_vec(&mappings).unwrap();

    let results = classify_tables(
        "mysql",
        &source,
        &target,
        &mappings,
        &HashMap::from([("customers".into(), schema("customers", users().columns))]),
        &HashMap::from([("clients".into(), schema("clients", users().columns))]),
    );

    assert_eq!(
        results
            .iter()
            .map(|r| (r.source_table.as_str(), r.target_table.as_str(), r.status))
            .collect::<Vec<_>>(),
        [
            (
                "unknown_source",
                "unknown_target",
                TableMappingStatus::Disabled
            ),
            ("customers", "clients", TableMappingStatus::Matched),
            ("missing", "clients", TableMappingStatus::Incompatible),
            ("customers", "clients", TableMappingStatus::Matched),
        ]
    );
    assert_eq!(
        results[2].incompatible_reason.as_deref(),
        Some("source table 'missing' not found")
    );
    assert_eq!(serde_json::to_vec(&mappings).unwrap(), before);
}

#[test]
fn automatic_unmapped_classification_keeps_catalog_order_and_empty_target_rule() {
    let source = vec![
        table_info("users", TableType::Table),
        table_info("", TableType::Table),
        table_info("users", TableType::View),
        table_info("source_only", TableType::Table),
    ];
    let target = vec![
        table_info("users", TableType::Table),
        table_info("", TableType::Table),
        table_info("target_only", TableType::Table),
    ];
    let results = classify_tables(
        "mysql",
        &source,
        &target,
        &[],
        &HashMap::new(),
        &HashMap::new(),
    );
    assert_eq!(
        results
            .iter()
            .map(|r| (r.source_table.as_str(), r.target_table.as_str(), r.status))
            .collect::<Vec<_>>(),
        [
            ("users", "users", TableMappingStatus::Incompatible),
            ("", "", TableMappingStatus::Incompatible),
            ("source_only", "", TableMappingStatus::UnmappedSource),
            ("", "", TableMappingStatus::UnmappedTarget),
            ("", "target_only", TableMappingStatus::UnmappedTarget),
        ]
    );
}
