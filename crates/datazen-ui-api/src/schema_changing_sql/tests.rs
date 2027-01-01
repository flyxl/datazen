use super::*;

#[test]
fn semicolons_in_literals_and_comments_are_masked() {
    assert_eq!(
        split_sql_statements("SELECT 1; SELECT 2"),
        vec!["SELECT 1", "SELECT 2"]
    );
    assert_eq!(
        split_sql_statements("SELECT ';'; SELECT 2;"),
        vec!["SELECT ' '", "SELECT 2"]
    );
    assert_eq!(
        split_sql_statements("SELECT \"a;b\"; SELECT 2"),
        vec!["SELECT \"a b\"", "SELECT 2"]
    );
    assert_eq!(
        split_sql_statements("SELECT `a;b`; SELECT 2"),
        vec!["SELECT `a b`", "SELECT 2"]
    );
    assert_eq!(
        split_sql_statements("SELECT [a;b]; SELECT 2"),
        vec!["SELECT [a b]", "SELECT 2"]
    );
    assert_eq!(
        split_sql_statements("-- a;b\nSELECT 1;"),
        vec!["-- a b\nSELECT 1"]
    );
    assert_eq!(
        split_sql_statements("/* a;b */ SELECT 1;"),
        vec!["/* a b */ SELECT 1"]
    );
    assert!(split_sql_statements("  ;  ").is_empty());
}

#[test]
fn escaped_and_doubled_quotes_keep_their_semicolons_masked() {
    let masked = mask_semicolons_in_literals("SELECT 'it''s;ok', 'a\\';b'");
    assert!(
        !masked.contains("';"),
        "semicolons inside strings are masked"
    );
    assert_eq!(
        split_sql_statements("SELECT 'it''s;ok'; SELECT 2"),
        vec!["SELECT 'it''s ok'", "SELECT 2"]
    );
}

#[test]
fn schema_changing_ddl_requires_create_or_drop_of_database_schema_table() {
    for sql in [
        "CREATE TABLE t (id int)",
        "create or replace temporary schema s",
        "DROP DATABASE d",
        "  CREATE   TABLE   t  ",
    ] {
        assert!(is_schema_changing_statement(sql), "{sql}");
    }
    for sql in [
        "",
        "ALTER TABLE t ADD c int",
        "CREATE VIEW v AS SELECT 1",
        "CREATE TABLESPACE ts",
        "SELECT * FROM t",
    ] {
        assert!(!is_schema_changing_statement(sql), "{sql}");
    }
}

#[test]
fn schema_mutating_ddl_covers_the_verb_family() {
    for sql in [
        "CREATE TABLE t (id int)",
        "ALTER TABLE t ADD c int",
        "DROP VIEW v",
        "TRUNCATE TABLE t",
        "RENAME TABLE a TO b",
        "COMMENT ON TABLE t IS 'x'",
    ] {
        assert!(is_schema_mutating_statement(sql), "{sql}");
    }
    assert!(!is_schema_mutating_statement("COMMENTARY x"));
    assert!(!is_schema_mutating_statement("INSERT INTO t VALUES (1)"));
}

#[test]
fn data_modifying_covers_dml_and_truncate() {
    for sql in [
        "INSERT INTO t VALUES (1)",
        "UPDATE t SET a=1",
        "DELETE FROM t",
        "REPLACE INTO t VALUES (1)",
        "MERGE INTO t USING s ON 1=1",
        "CALL proc()",
        "TRUNCATE t",
    ] {
        assert!(is_data_modifying_statement(sql), "{sql}");
    }
    assert!(!is_data_modifying_statement("SELECT 1"));
    assert!(!is_data_modifying_statement("CALLING x"));
}

#[test]
fn script_level_checks_split_statements() {
    let script = "SELECT 1; CREATE TABLE t (id int); DROP VIEW v; INSERT INTO t VALUES (1);";
    assert!(sql_contains_schema_changing_ddl(script));
    assert!(sql_may_mutate_schema(script));
    assert!(sql_contains_data_modifying(script));
    assert!(!sql_contains_schema_changing_ddl(
        "SELECT 'CREATE TABLE x'; SELECT 2"
    ));
    assert!(!sql_contains_data_modifying(
        "SELECT 'INSERT INTO x'; SELECT 2"
    ));
}

#[test]
fn crate_root_surface_is_reexported() {
    let _ = crate::mask_semicolons_in_literals;
    let _ = crate::split_sql_statements;
    let _ = crate::is_schema_changing_statement;
    let _ = crate::sql_contains_schema_changing_ddl;
    let _ = crate::is_schema_mutating_statement;
    let _ = crate::sql_may_mutate_schema;
    let _ = crate::is_data_modifying_statement;
    let _ = crate::sql_contains_data_modifying;
}
