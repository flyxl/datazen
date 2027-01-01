use super::*;

#[test]
fn self_overwrite_detected_by_complete_logical_relation() {
    let mut source = super::super::model::Endpoint {
        db_session_id: "session".into(),
        database: "catalog".into(),
        schema: None,
    };
    let mut target = source.clone();
    assert!(is_self_table_overwrite(&source, &target, "users", "users"));
    assert!(!is_self_table_overwrite(
        &source, &target, "users", "clients"
    ));
    target.schema = Some("  ".into());
    assert!(is_self_table_overwrite(&source, &target, "users", "users"));
    source.schema = Some(" selected ".into());
    target.schema = Some("selected".into());
    assert!(is_self_table_overwrite(&source, &target, "users", "users"));
    target.schema = Some("other".into());
    assert!(!is_self_table_overwrite(&source, &target, "users", "users"));
    target.schema = source.schema.clone();
    target.database = "other_catalog".into();
    assert!(!is_self_table_overwrite(&source, &target, "users", "users"));
    target.database = source.database.clone();
    target.db_session_id = "other_session".into();
    assert!(!is_self_table_overwrite(&source, &target, "users", "users"));
}

#[test]
fn truncate_sql_quotes_table() {
    let sql = build_truncate_sql("users", '"');
    assert_eq!(sql, r#"TRUNCATE TABLE "users""#);
}

#[test]
fn cross_family_source_select_uses_postgres_double_quotes() {
    let cols = vec![ColumnMapping {
        source_column: "id".into(),
        target_column: "id".into(),
        skip: false,
        target_native_type: None,
    }];
    let refs: Vec<&ColumnMapping> = cols.iter().collect();
    let src_quote = '"';
    let select_cols: Vec<String> = refs
        .iter()
        .map(|c| quote_ident_sql(&c.source_column, src_quote))
        .collect();
    let src_table_ref =
        qualify_relation_sql("postgresql", Some("goecoride"), None, "users", src_quote);
    let sql = format!("SELECT {} FROM {}", select_cols.join(", "), src_table_ref);
    assert_eq!(sql, r#"SELECT "id" FROM "users""#);
}

#[test]
fn mysql_transfer_uses_catalog_qualified_table_refs() {
    let src_ref = qualify_relation_sql("mysql", Some("srcdb"), None, "users", '`');
    let tgt_ref = qualify_relation_sql("mysql", Some("tgtdb"), None, "users", '`');
    assert_eq!(src_ref, "`srcdb`.`users`");
    assert_eq!(tgt_ref, "`tgtdb`.`users`");
    assert_eq!(
        build_truncate_sql_ref(&tgt_ref),
        "TRUNCATE TABLE `tgtdb`.`users`"
    );
}
