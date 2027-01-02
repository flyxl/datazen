use super::*;
use crate::{types::ColumnSchema, DatabaseTypeMeta};

fn registry() -> DatabaseRegistry {
    let mut registry = DatabaseRegistry::default();
    registry.register_metas(vec![
        (
            "postgresql".to_owned(),
            DatabaseTypeMeta {
                quote_char: "\"".to_owned(),
                ..Default::default()
            },
        ),
        (
            "mysql".to_owned(),
            DatabaseTypeMeta {
                quote_char: "`".to_owned(),
                ..Default::default()
            },
        ),
    ]);
    registry
}

#[test]
fn generate_with_columns_uses_the_full_generator_and_schema_prefix() {
    let schema = TableSchema {
        table_name: "users".to_owned(),
        columns: ["id", "name"]
            .into_iter()
            .map(|name| ColumnSchema {
                name: name.to_owned(),
                data_type: String::new(),
                nullable: true,
                default_value: None,
                is_primary_key: None,
                is_auto_increment: None,
                comment: None,
            })
            .collect(),
        primary_keys: Vec::new(),
        indexes: Vec::new(),
        foreign_keys: Vec::new(),
    };
    let opts = GenerateFallbackOptions {
        schema_prefix: Some("public"),
        table_name: "users",
        table_ref_label: None,
        registry: &registry(),
    };
    let sql = generate_table_sql_with_fallbacks(
        Some(&schema),
        GeneratedSqlType::Insert,
        "postgresql",
        &opts,
    );
    assert!(sql.contains("\"id\""));
    assert!(sql.contains("\"name\""));
    assert!(sql.contains("INSERT INTO \"public\".\"users\""));
}

#[test]
fn generate_fallbacks_pin_select_and_comment_text() {
    let registry = registry();
    let select = GenerateFallbackOptions {
        schema_prefix: Some("public"),
        table_name: "users",
        table_ref_label: None,
        registry: &registry,
    };
    assert_eq!(
        generate_table_sql_with_fallbacks(None, GeneratedSqlType::Select, "postgresql", &select),
        "SELECT *\nFROM \"public\".\"users\";"
    );

    let insert = GenerateFallbackOptions {
        schema_prefix: None,
        table_name: "users",
        table_ref_label: Some("mydb.users"),
        registry: &registry,
    };
    assert_eq!(
        generate_table_sql_with_fallbacks(None, GeneratedSqlType::Insert, "mysql", &insert),
        "/* No column metadata available for mydb.users */"
    );
    let no_label = GenerateFallbackOptions {
        table_ref_label: None,
        ..insert
    };
    assert_eq!(
        generate_table_sql_with_fallbacks(None, GeneratedSqlType::Update, "mysql", &no_label),
        "/* No column metadata available for users */"
    );
}

#[test]
fn crate_root_reexports_the_schema_for_sql_surface() {
    fn resolves<T: 'static + ?Sized>() {}
    resolves::<crate::RelationRef>();
    resolves::<crate::ReadColumnsRow>();
    resolves::<crate::GenerateFallbackOptions>();
    let registry = registry();
    let opts = crate::GenerateFallbackOptions {
        schema_prefix: None,
        table_name: "t",
        table_ref_label: None,
        registry: &registry,
    };
    assert_eq!(
        crate::generate_table_sql_with_fallbacks(None, GeneratedSqlType::Select, "mysql", &opts),
        "SELECT *\nFROM `t`;"
    );
}
