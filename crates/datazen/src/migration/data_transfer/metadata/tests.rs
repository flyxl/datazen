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
