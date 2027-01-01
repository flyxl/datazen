use super::*;
#[test]
fn fresh_table_check_rejects_views_and_other_schemas() {
    let table = |table_type, schema: &str| TableInfo {
        name: "orders".into(),
        schema: Some(schema.into()),
        table_type,
        row_count: None,
    };
    assert!(fresh_table_matches(
        &table(TableType::Table, "public"),
        "public"
    ));
    assert!(!fresh_table_matches(
        &table(TableType::View, "public"),
        "public"
    ));
    assert!(!fresh_table_matches(
        &table(TableType::Table, "other"),
        "public"
    ));
}
