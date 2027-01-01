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
