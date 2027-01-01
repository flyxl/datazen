use crate::{MemoryWorkspace, QueryApi, Setting, SettingsApi, WorkspaceApi};

#[test]
fn execute_answers_fixed_sql_with_a_page() {
    let mut workspace = MemoryWorkspace::new();
    workspace.connect("local").unwrap();
    let page = workspace.execute("select 1").unwrap();
    assert_eq!(page.table, "result");
    assert_eq!(page.columns, vec!["1".to_owned()]);
    assert_eq!(page.rows, vec![vec!["1".to_owned()]]);
    assert_eq!(page.read_only.as_deref(), Some("query result"));

    let page = workspace.execute("SELECT  *  FROM customers;").unwrap();
    assert_eq!(page.columns[1], "name");
    assert_eq!(
        page.rows.len(),
        40,
        "under the 100-row cap the whole table returns"
    );
    assert_eq!(page.rows[0][1], "customer-0");

    workspace
        .write_setting(Setting::QueryMaxRows { rows: 10 })
        .unwrap();
    let page = workspace.execute("select * from customers").unwrap();
    assert_eq!(page.rows.len(), 10, "the query cap comes from the setting");
}

#[test]
fn unknown_sql_is_an_error_and_changes_nothing() {
    let mut workspace = MemoryWorkspace::new();
    workspace.connect("local").unwrap();
    workspace
        .open_table("customers", 0, 25, None, None)
        .unwrap();
    workspace.stage_cell(0, "name", "staged".into()).unwrap();
    let before = workspace
        .open_table("customers", 0, 25, None, None)
        .unwrap();

    assert!(workspace.execute("drop table customers").is_err());
    assert!(workspace.execute("").is_err());

    let after = workspace
        .open_table("customers", 0, 25, None, None)
        .unwrap();
    assert_eq!(
        after.rows, before.rows,
        "the table and its staged values are untouched"
    );
    workspace.stage_cell(1, "name", "more".into()).unwrap();
    let page = workspace
        .open_table("customers", 0, 25, None, None)
        .unwrap();
    assert_eq!(
        page.rows[1][1], "more",
        "staging still works after failed executes"
    );
}

#[test]
fn execute_without_a_session_is_an_error() {
    let mut workspace = MemoryWorkspace::new();
    assert!(workspace.execute("select 1").is_err());
}
