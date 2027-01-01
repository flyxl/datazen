use super::*;
use datazen_driver_api::{TableInfo, TableType};

#[test]
fn ordinary_fk_scope_uses_unique_display_and_physical_namespaces() {
    let mut targets = LiveTableTargets::default();
    let table = TableInfo {
        name: "same.name".into(),
        schema: None,
        table_type: TableType::Table,
        row_count: None,
    };
    targets.remember("db", &table);
    targets.remember_export_relation("db", "display", &table);
    let resolved = targets.resolve(&table.name).unwrap();
    assert_eq!(
        targets
            .ordinary_structure_schema(&table.name, &resolved)
            .as_deref(),
        Some("display")
    );
    let wrong = TableTarget {
        database: resolved.database.clone(),
        schema: Some("display".into()),
    };
    assert!(targets
        .ordinary_structure_schema(&table.name, &wrong)
        .is_none());
    targets.remember_export_relation("different", "same-display", &table);
    assert!(targets
        .ordinary_structure_schema(&table.name, &resolved)
        .is_none());
}

#[test]
fn er_manifest_uses_one_exact_physical_schema_and_literal_table_names() {
    let mut targets = LiveTableTargets::default();
    let table = |schema: &str, name: &str| TableInfo {
        name: name.into(),
        schema: Some(schema.into()),
        table_type: TableType::Table,
        row_count: None,
    };
    targets.remember_export_relation("db", "display-a", &table("physical.a", "t.name"));
    targets.remember_export_relation("db", "display-b", &table("physical.b", "t.name"));
    assert_eq!(
        targets.er_schema("db", "display-a", &["t.name".into()]),
        Some(Some("physical.a".into()))
    );
    assert_eq!(
        targets.er_schema("db", "display-b", &["t.name".into()]),
        Some(Some("physical.b".into()))
    );
    assert_eq!(targets.er_schema("db", "display-a", &["name".into()]), None);
    assert_eq!(
        targets.er_schema("other", "display-a", &["t.name".into()]),
        None
    );
    targets.remember_export_relation("db", "display-a", &table("wrong", "other"));
    assert_eq!(
        targets.er_schema("db", "display-a", &["t.name".into(), "other".into()]),
        None
    );
}
