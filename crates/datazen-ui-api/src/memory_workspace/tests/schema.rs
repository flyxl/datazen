use crate::{ColumnDraft, MemoryWorkspace, WorkspaceApi};

#[test]
fn column_drafts_are_data_not_state_changes() {
    let add = ColumnDraft::AddColumn {
        name: "score".into(),
        sql_type: "int".into(),
    };
    let retype = ColumnDraft::ChangeType {
        column: "name".into(),
        sql_type: "varchar(80)".into(),
    };
    let mut workspace = MemoryWorkspace::new();
    workspace.connect("local").unwrap();
    let before = workspace.table_columns("customers").unwrap();
    let drafts = vec![add, retype];
    let after = workspace.table_columns("customers").unwrap();
    assert_eq!(before, after, "drafts alone change no columns");
    assert_eq!(drafts.len(), 2);
}

#[test]
fn drafts_preview_as_alter_statements() {
    let add = ColumnDraft::AddColumn {
        name: "score".into(),
        sql_type: "int".into(),
    };
    assert_eq!(
        add.sql("customers"),
        "ALTER TABLE customers ADD COLUMN score int;"
    );
    let retype = ColumnDraft::ChangeType {
        column: "name".into(),
        sql_type: "varchar(80)".into(),
    };
    assert_eq!(
        retype.sql("customers"),
        "ALTER TABLE customers ALTER COLUMN name TYPE varchar(80);",
        "a retype draft shows its ALTER COLUMN ... TYPE SQL"
    );
}

#[test]
fn applying_a_draft_adds_the_column_and_the_port_records_it() {
    let mut workspace = MemoryWorkspace::new();
    workspace.connect("local").unwrap();
    let sql = "ALTER TABLE customers ADD COLUMN score int;";
    workspace.apply_ddl("customers", sql).unwrap();
    let columns = workspace.table_columns("customers").unwrap();
    assert_eq!(columns.len(), 9);
    assert_eq!(columns[8].name, "score");
    assert_eq!(columns[8].sql_type, "int");
    let page = workspace
        .open_table("customers", 0, 25, None, None)
        .unwrap();
    assert!(
        page.rows.iter().all(|row| row.len() == 9),
        "rows grow with the column"
    );
    assert_eq!(page.rows[0][8], "NULL");
    assert_eq!(
        workspace.applied_ddl(),
        vec![sql.to_owned()],
        "the port records what it applied"
    );

    workspace
        .apply_ddl(
            "customers",
            "ALTER TABLE customers ALTER COLUMN score TYPE bigint;",
        )
        .unwrap();
    assert_eq!(
        workspace.table_columns("customers").unwrap()[8].sql_type,
        "bigint"
    );
}

#[test]
fn a_failed_apply_changes_nothing() {
    let mut workspace = MemoryWorkspace::new();
    workspace.connect("local").unwrap();
    assert!(workspace
        .apply_ddl("orders", "ALTER TABLE orders ADD COLUMN x int;")
        .is_err());
    assert_eq!(
        workspace.table_columns("orders").unwrap().len(),
        2,
        "read-only tables refuse"
    );
    assert!(workspace
        .apply_ddl("customers", "DROP TABLE nope;")
        .is_err());
    assert_eq!(
        workspace.table_columns("customers").unwrap().len(),
        8,
        "unknown statements refuse"
    );
    assert!(
        workspace
            .apply_ddl(
                "customers",
                "ALTER TABLE customers ADD COLUMN ok int;\nDROP TABLE nope;"
            )
            .is_err(),
        "one bad line fails the whole script"
    );
    assert_eq!(
        workspace.table_columns("customers").unwrap().len(),
        8,
        "nothing half-applied"
    );
    assert!(
        workspace.applied_ddl().is_empty(),
        "failures are not recorded"
    );
}

#[test]
fn table_ddl_returns_the_create_statement_or_empty() {
    let mut workspace = MemoryWorkspace::new();
    workspace.connect("local").unwrap();
    let ddl = workspace.table_ddl("customers").unwrap();
    assert!(ddl.starts_with("CREATE TABLE customers ("));
    assert!(ddl.contains("  id text"));
    assert!(ddl.contains("  name text"));
    assert!(ddl.ends_with(");"));
    assert_eq!(
        workspace.table_ddl("catalog").unwrap(),
        "",
        "external schema tables have no DDL to show"
    );
    assert!(workspace.table_ddl("missing").is_err());
}

#[test]
fn table_columns_lists_one_entry_per_column() {
    let mut workspace = MemoryWorkspace::new();
    workspace.connect("local").unwrap();
    let columns = workspace.table_columns("customers").unwrap();
    assert_eq!(columns.len(), 8, "one row per column");
    assert_eq!(columns[0].name, "id");
    assert_eq!(columns[0].sql_type, "text");
    assert!(!columns[0].nullable, "the first column is the key");
    assert_eq!(columns[1].name, "name");
    assert!(columns[1].nullable);
    assert!(workspace.table_columns("missing").is_err());
}

#[test]
fn a_compound_index_keeps_its_column_order() {
    let mut workspace = MemoryWorkspace::new();
    workspace.connect("local").unwrap();
    let indexes = workspace.table_indexes("customers").unwrap();
    assert_eq!(indexes.len(), 2);
    assert_eq!(indexes[0].name, "customers_pkey");
    assert_eq!(indexes[0].columns, vec!["id"]);
    assert!(indexes[0].unique);
    assert_eq!(
        indexes[1].columns,
        vec!["name", "city"],
        "the compound index keeps its column order"
    );
    assert!(!indexes[1].unique);
    assert!(workspace.table_indexes("missing").is_err());
}

#[test]
fn a_compound_foreign_key_is_not_split() {
    let mut workspace = MemoryWorkspace::new();
    workspace.connect("local").unwrap();
    let keys = workspace.table_foreign_keys("orders").unwrap();
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0].name, "orders_customer_fk");
    assert_eq!(
        keys[0].columns,
        vec!["id", "name"],
        "this side stays together"
    );
    assert_eq!(keys[0].target_table, "customers");
    assert_eq!(
        keys[0].target_columns,
        vec!["id", "name"],
        "the target side too"
    );
    assert!(workspace.table_foreign_keys("catalog").unwrap().is_empty());
    assert!(workspace.table_foreign_keys("missing").is_err());
}
