use super::*;

// The test driver uses a deliberately different separator. No engine
// identity or connection is needed to exercise the host's policy.
const EDITOR: QueryEditor = QueryEditor {
    implicit_database: None,
    split: |sql| match sql {
        "" => Err("incomplete"),
        _ => Ok(sql.split('|').map(str::to_owned).collect()),
    },
    validation: ScriptValidation::ReadOnlySelect,
    count_error: "count",
    statement_error: "statement",
    accepts_column_target: |_, _| false,
    bound_columns: false,
};

#[test]
fn single_read_requires_driver_support_and_one_safe_statement() {
    assert!(!single_read(None, "SELECT 1"));
    assert!(!single_read(Some(&EDITOR), ""));
    assert!(!single_read(Some(&EDITOR), "SELECT 1|SELECT 2"));
    assert!(!single_read(Some(&EDITOR), "SELECT 1; DELETE FROM t"));
    assert!(single_read(Some(&EDITOR), "SELECT ';'"));
}

#[test]
fn scripts_keep_driver_order_and_check_each_statement_and_count() {
    assert_eq!(statements(&EDITOR, ""), Err("incomplete".into()));
    assert_eq!(statements(&EDITOR, "SELECT 1"), Err("count".into()));
    assert_eq!(
        statements(&EDITOR, "SELECT 2|SELECT 1"),
        Ok(vec!["SELECT 2".into(), "SELECT 1".into()])
    );
    let twenty = ["SELECT 1"; 20].join("|");
    assert!(statements(&EDITOR, &twenty).is_ok());
    assert_eq!(
        statements(&EDITOR, &(twenty + "|SELECT 1")),
        Err("count".into())
    );
    for sql in [
        "UPDATE t SET x=1|SELECT 1",
        "SELECT 1|SELECT 2; DELETE FROM t",
    ] {
        assert_eq!(statements(&EDITOR, sql), Err("statement".into()));
    }
}
