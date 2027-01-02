use super::*;
#[test]
fn schema_is_explicit_and_catalog_and_literal_names_remain_unchanged() {
    let mut endpoint = Endpoint {
        db_session_id: "session".into(),
        database: "catalog".into(),
        schema: None,
    };
    assert_eq!(
        metadata_relation_ref(&endpoint, "literal.table").unwrap(),
        "literal.table"
    );
    endpoint.schema = Some(" \t".into());
    assert_eq!(metadata_relation_ref(&endpoint, "table").unwrap(), "table");
    endpoint.schema = Some(" Selected ".into());
    assert_eq!(
        metadata_relation_ref(&endpoint, "literal.table").unwrap(),
        "Selected.literal.table"
    );
    assert_eq!(
        metadata_relation_ref(&endpoint, "quoted\"name").unwrap(),
        "Selected.quoted\"name"
    );
    endpoint.schema = Some("ambiguous.schema".into());
    assert!(metadata_relation_ref(&endpoint, "table").is_err());
}
#[test]
fn table_listing_scope_does_not_treat_catalog_as_schema() {
    let mut endpoint = Endpoint {
        db_session_id: "s".into(),
        database: "mysql_catalog".into(),
        schema: None,
    };
    let table = datazen_driver_api::TableInfo {
        name: "t".into(),
        schema: Some("mysql_catalog".into()),
        table_type: datazen_driver_api::TableType::Table,
        row_count: None,
    };
    assert!(table_in_endpoint_schema(&endpoint, &table));
    endpoint.schema = Some("selected".into());
    assert!(!table_in_endpoint_schema(&endpoint, &table));
    let selected = datazen_driver_api::TableInfo {
        schema: Some("selected".into()),
        ..table
    };
    assert!(table_in_endpoint_schema(&endpoint, &selected));
}

#[test]
fn legacy_endpoint_database_selection_falls_back_only_on_blank_input() {
    for (selected, default, expected) in [
        (Some("  选定-库  "), Some("fallback"), "选定-库"),
        (Some("\u{2003}"), Some("  Default  "), "Default"),
        (None, Some("\t db \n"), "db"),
        (None, Some(" \t"), ""),
        (Some(""), None, ""),
        (None, None, ""),
    ] {
        assert_eq!(resolve_db_name(selected, default), expected);
    }
}

#[test]
fn legacy_self_database_path_requires_exact_session_database_and_normalized_schema() {
    assert!(is_self_database("s", "s", "db", "db", Some(" A "), Some("A")));
    assert!(is_self_database("s", "s", "db", "db", None, Some(" \t")));
    assert!(!is_self_database("s", "s", "db", "db", Some("A"), Some("a")));
    assert!(!is_self_database("s", "other", "db", "db", None, None));
    assert!(!is_self_database("s", "s", "DB", "db", None, None));
    assert!(!is_self_database("s", "s", " db", "db", None, None));
}
