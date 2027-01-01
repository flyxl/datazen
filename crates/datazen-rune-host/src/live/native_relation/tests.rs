use super::{fresh_kind_matches, sql};
use datazen_driver_api::{TableInfo, TableType};
use datazen_ui_api::{NativeRelationKind, NativeStructureTarget};

fn table(table_type: TableType) -> TableInfo {
    TableInfo {
        name: "events".into(),
        schema: Some("archive".into()),
        table_type,
        row_count: None,
    }
}

#[test]
fn fresh_catalog_kind_must_match_before_deletion() {
    assert!(fresh_kind_matches(
        NativeRelationKind::Table,
        &table(TableType::Table),
        "archive"
    ));
    assert!(fresh_kind_matches(
        NativeRelationKind::View,
        &table(TableType::View),
        "archive"
    ));
    assert!(fresh_kind_matches(
        NativeRelationKind::MaterializedView,
        &table(TableType::MaterializedView),
        "archive"
    ));
    assert!(!fresh_kind_matches(
        NativeRelationKind::View,
        &table(TableType::MaterializedView),
        "archive"
    ));
    assert!(!fresh_kind_matches(
        NativeRelationKind::Table,
        &table(TableType::View),
        "archive"
    ));
    assert!(!fresh_kind_matches(
        NativeRelationKind::Table,
        &table(TableType::SystemTable),
        "archive"
    ));
}

#[test]
fn table_and_view_sql_quote_exact_schema_and_relation_names() {
    let quote = |name: &str| format!("\"{}\"", name.replace('"', "\"\""));
    let target = NativeStructureTarget {
        connection: "connection".into(),
        session: 4,
        database: "db".into(),
        schema: "odd\"schema".into(),
        table: "odd\"table".into(),
    };
    assert_eq!(
        sql(quote, &target, NativeRelationKind::Table),
        "DROP TABLE \"odd\"\"schema\".\"odd\"\"table\""
    );
    assert_eq!(
        sql(quote, &target, NativeRelationKind::View),
        "DROP VIEW \"odd\"\"schema\".\"odd\"\"table\""
    );
    assert_eq!(
        sql(quote, &target, NativeRelationKind::MaterializedView),
        "DROP MATERIALIZED VIEW \"odd\"\"schema\".\"odd\"\"table\""
    );
}
