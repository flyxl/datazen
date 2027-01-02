use datazen_driver_api::{TableInfo, TableType};
use datazen_sql::schema;

#[test]
fn table_catalog_keeps_the_original_wire_and_public_type_paths() {
    for (kind, literal) in [
        (TableType::Table, "table"),
        (TableType::View, "view"),
        (TableType::MaterializedView, "materializedView"),
        (TableType::SystemTable, "systemTable"),
    ] {
        let canonical: schema::TableType = kind;
        assert_eq!(canonical.as_str(), literal);
        assert_eq!(
            serde_json::to_string(&kind).unwrap(),
            format!("\"{literal}\"")
        );
        assert_eq!(
            serde_json::from_str::<TableType>(&format!("\"{literal}\"")).unwrap(),
            kind
        );
        for row_count in [None, Some(i64::MIN), Some(i64::MAX)] {
            let row: schema::TableInfo = TableInfo {
                name: "literal.dot".into(),
                schema: Some("raw.schema".into()),
                table_type: canonical,
                row_count,
            };
            let original: TableInfo = row;
            let count = serde_json::to_string(&row_count).unwrap();
            assert_eq!(
                serde_json::to_string(&original).unwrap(),
                format!(
                    "{{\"name\":\"literal.dot\",\"schema\":\"raw.schema\",\"tableType\":\"{literal}\",\"rowCount\":{count}}}"
                )
            );
            assert_eq!(
                serde_json::from_str::<TableInfo>(&serde_json::to_string(&original).unwrap())
                    .unwrap(),
                original
            );
        }
    }
}

#[test]
fn table_catalog_retains_nullable_fields_and_rejects_an_unknown_kind() {
    let sparse: TableInfo =
        serde_json::from_str(r#"{"name":"t","tableType":"table","futureField":true}"#).unwrap();
    let nulls: TableInfo =
        serde_json::from_str(r#"{"name":"t","schema":null,"tableType":"table","rowCount":null}"#)
            .unwrap();
    assert_eq!(sparse, nulls);
    assert_eq!(
        serde_json::to_string(&sparse).unwrap(),
        r#"{"name":"t","schema":null,"tableType":"table","rowCount":null}"#
    );
    for raw in [
        r#"{"name":"t"}"#,
        r#"{"name":"t","tableType":"unknown"}"#,
        r#"{"name":"t","tableType":"Table"}"#,
        r#"{"name":"t","tableType":"table","rowCount":9223372036854775808}"#,
    ] {
        assert!(serde_json::from_str::<TableInfo>(raw).is_err(), "{raw}");
    }
}
