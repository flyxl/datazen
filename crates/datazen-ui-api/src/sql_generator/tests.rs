use super::*;
use crate::IndexInfo;

fn column(name: &str, data_type: &str) -> ColumnSchema {
    ColumnSchema {
        name: name.to_owned(),
        data_type: data_type.to_owned(),
        nullable: true,
        default_value: None,
        is_primary_key: None,
        is_auto_increment: None,
        comment: None,
    }
}

fn schema(columns: Vec<ColumnSchema>, primary_keys: Vec<String>) -> TableSchema {
    TableSchema {
        table_name: "users".to_owned(),
        columns,
        primary_keys,
        indexes: Vec::<IndexInfo>::new(),
        foreign_keys: Vec::new(),
    }
}

#[test]
fn generated_types_keep_their_literals() {
    assert_eq!(GeneratedSqlType::Select.as_str(), "select");
    assert_eq!(GeneratedSqlType::Insert.as_str(), "insert");
    assert_eq!(GeneratedSqlType::Update.as_str(), "update");
    assert_eq!(GeneratedSqlType::Delete.as_str(), "delete");
}

#[test]
fn quoting_follows_the_configured_character() {
    assert_eq!(BaseTableSqlGenerator::new("\"").quote("a\"b"), "\"a\"\"b\"");
    assert_eq!(BaseTableSqlGenerator::new("`").quote("a`b"), "`a``b`");
    assert_eq!(BaseTableSqlGenerator::new("[").quote("a]b"), "[a]]b]");
    assert_eq!(BaseTableSqlGenerator::new("").quote("a"), "a");
}

#[test]
fn table_ref_uses_schema_prefix_only_when_nonblank() {
    let base = BaseTableSqlGenerator::new("\"");
    assert_eq!(base.format_table_ref("users", None), "\"users\"");
    assert_eq!(base.format_table_ref("users", Some("  ")), "\"users\"");
    assert_eq!(
        base.format_table_ref("users", Some(" pub ")),
        "\"pub\".\"users\""
    );
}

#[test]
fn select_and_insert_templates() {
    let base = BaseTableSqlGenerator::new("\"");
    let empty = schema(Vec::new(), Vec::new());
    assert_eq!(
        base.generate_sql(GeneratedSqlType::Select, "\"users\"", &empty),
        "SELECT *\nFROM \"users\";"
    );
    assert_eq!(
        base.generate_sql(GeneratedSqlType::Insert, "\"users\"", &empty),
        "INSERT INTO \"users\"\nDEFAULT VALUES;"
    );

    let full = schema(
        vec![column("id", "int"), column("name", "varchar")],
        vec!["id".to_owned()],
    );
    assert_eq!(
        base.generate_sql(GeneratedSqlType::Select, "\"users\"", &full),
        "SELECT \"id\", \"name\"\nFROM \"users\";"
    );
    assert_eq!(
        base.generate_sql(GeneratedSqlType::Insert, "\"users\"", &full),
        "INSERT INTO \"users\" (\n  \"id\",\n  \"name\"\n) VALUES (\n  0,\n  ''\n);"
    );
}

#[test]
fn insert_respects_defaults_and_skips_auto_increment() {
    let base = BaseTableSqlGenerator::new("\"");
    let mut id = column("id", "BIGINT");
    id.is_auto_increment = Some(true);
    let mut created = column("created_at", "timestamp");
    created.default_value = Some("CURRENT_TIMESTAMP".to_owned());
    let full = schema(
        vec![id, created, column("count", "numeric(10)")],
        Vec::new(),
    );
    assert_eq!(
        base.generate_insert("t", &full),
        "INSERT INTO t (\n  \"created_at\",\n  \"count\"\n) VALUES (\n  CURRENT_TIMESTAMP,\n  0\n);"
    );
    let only_auto = schema(
        vec![{
            let mut c = column("id", "int");
            c.is_auto_increment = Some(true);
            c
        }],
        Vec::new(),
    );
    assert_eq!(
        base.generate_insert("t", &only_auto),
        "INSERT INTO t\nDEFAULT VALUES;"
    );
}

#[test]
fn update_and_delete_use_primary_keys_or_warn() {
    let base = BaseTableSqlGenerator::new("\"");
    let full = schema(
        vec![column("id", "int"), column("name", "text")],
        vec!["id".to_owned()],
    );
    assert_eq!(
        base.generate_sql(GeneratedSqlType::Update, "t", &full),
        "UPDATE t\nSET\n  \"name\" = ''\nWHERE \"id\" = ;"
    );
    assert_eq!(
        base.generate_sql(GeneratedSqlType::Delete, "t", &full),
        "DELETE FROM t\nWHERE \"id\" = ;"
    );
    let no_pk = schema(vec![column("name", "text")], Vec::new());
    assert_eq!(
        base.generate_sql(GeneratedSqlType::Delete, "t", &no_pk),
        "DELETE FROM t\nWHERE /* WARNING: Primary Key not found. Specify condition */;"
    );
    let empty = schema(Vec::new(), Vec::new());
    assert_eq!(
        base.generate_update("t", &empty),
        "/* No column metadata available for UPDATE t */"
    );
    assert_eq!(
        base.generate_delete("t", &empty),
        "/* No column metadata available for DELETE t */"
    );
}

#[test]
fn identifier_and_generation_use_the_injected_dialect() {
    let dialect = TableSqlDialect {
        format_table_ref: Box::new(|table, schema| match schema {
            Some(schema) => format!("db.{schema}.{table}"),
            None => format!("db.{table}"),
        }),
        generate_sql: Box::new(|kind, table_ref, _| format!("{kind} {table_ref}")),
    };
    assert_eq!(
        format_table_identifier("users", Some("pub"), Some(&dialect), "\""),
        "db.pub.users"
    );
    assert_eq!(
        format_table_identifier("users", None, Some(&dialect), "\""),
        "db.users"
    );
    let result = generate_table_sql(
        &schema(Vec::new(), Vec::new()),
        GeneratedSqlType::Select,
        Some("pub"),
        Some(&dialect),
        "\"",
    );
    assert_eq!(result, "select db.pub.users");

    assert_eq!(
        format_table_identifier("users", Some("pub"), None, "`"),
        "`pub`.`users`"
    );
    assert_eq!(
        generate_table_sql(
            &schema(Vec::new(), Vec::new()),
            GeneratedSqlType::Select,
            None,
            None,
            "\""
        ),
        "SELECT *\nFROM \"users\";"
    );
}

#[test]
fn crate_root_surface_is_reexported() {
    let _ = crate::format_table_identifier;
    let _ = crate::generate_table_sql;
    let _: Option<crate::GeneratedSqlType> = None;
    let _: Option<crate::BaseTableSqlGenerator> = None;
    let _: Option<crate::TableSqlDialect> = None;
    assert_eq!(crate::GeneratedSqlType::Delete.as_str(), "delete");
}
