use super::*;

#[test]
fn structure_fk_actions_leave_missing_and_unrecognized_rules_unknown() {
    for unknown in ["", " ", "UNKNOWN", "NO_ACTION", "-"] {
        assert_eq!(known_fk_action(unknown), None);
    }
    assert_eq!(known_fk_action("CASCADE").as_deref(), Some("CASCADE"));
    assert_eq!(known_fk_action("NO ACTION").as_deref(), Some("NO ACTION"));
    assert_eq!(known_fk_action("SET NULL").as_deref(), Some("SET NULL"));
}

fn prior_project(
    schema: &TableSchema,
    ddl: String,
    include_actions: bool,
) -> (TableStructure, Vec<NativeForeignKeyActions>) {
    let borrowed_key = |key: &ForeignKeyInfo| ForeignKeySpec {
        name: key.name.clone(),
        columns: key.columns.clone(),
        target_table: key.referenced_table.clone(),
        target_columns: key.referenced_columns.clone(),
    };
    let actions = if include_actions {
        schema
            .foreign_keys
            .iter()
            .map(|key| NativeForeignKeyActions {
                key: borrowed_key(key),
                on_update: known_fk_action(&key.on_update),
                on_delete: known_fk_action(&key.on_delete),
            })
            .collect()
    } else {
        Vec::new()
    };
    let structure = TableStructure {
        ddl,
        columns: schema
            .columns
            .iter()
            .map(|column| ColumnSpec {
                name: column.name.clone(),
                sql_type: column.data_type.clone(),
                nullable: column.nullable,
            })
            .collect(),
        column_details: schema
            .columns
            .iter()
            .map(|column| StructureColumnDetail {
                name: column.name.clone(),
                default_value: column.default_value.clone(),
                comment: column.comment.clone(),
                auto_increment: column.is_auto_increment,
            })
            .collect(),
        column_error: None,
        primary_keys: schema.effective_primary_keys(),
        indexes: schema
            .indexes
            .iter()
            .map(|index| IndexSpec {
                name: index.name.clone(),
                columns: index.columns.clone(),
                unique: index.is_unique,
                index_type: (!index.index_type.trim().is_empty()).then(|| index.index_type.clone()),
                primary: Some(index.is_primary),
            })
            .collect(),
        primary_index_names: schema
            .indexes
            .iter()
            .filter(|item| item.is_primary)
            .map(|item| item.name.clone())
            .collect(),
        foreign_keys: schema.foreign_keys.iter().map(borrowed_key).collect(),
    };
    (structure, actions)
}

#[test]
fn owned_structure_moves_real_sqlite_catalog_values_without_changing_the_view() {
    use crate::live::tests::opened_sqlite_adapter;

    let scratch = tempfile::tempdir().unwrap();
    let host = opened_sqlite_adapter(scratch.path(), "live.db", false);
    let (driver, handle, target) = {
        let live = host.session.lock().unwrap();
        (
            live.driver.clone().unwrap(),
            live.handle.clone().unwrap(),
            live.table_targets.resolve("users").unwrap(),
        )
    };
    let (schema, ddl) = host.sync_runtime.block_on(async {
        let create = [
            "CREATE TABLE shape_parent (a INTEGER, b INTEGER, PRIMARY KEY(a, b))",
            "CREATE TABLE shape_child (
                 id INTEGER PRIMARY KEY AUTOINCREMENT, a INTEGER, b INTEGER,
                 detail VARCHAR(80) DEFAULT 'default payload',
                 CONSTRAINT shape_fk FOREIGN KEY(a,b) REFERENCES shape_parent(a,b)
                    ON UPDATE CASCADE ON DELETE SET NULL
             )",
            "CREATE UNIQUE INDEX shape_secondary ON shape_child(detail, a)",
        ];
        for statement in create {
            driver.execute(&handle, statement).await.unwrap();
        }
        let schema = driver
            .get_table_schema(
                &handle,
                "shape_child",
                &target.database,
                target.schema.as_deref(),
            )
            .await
            .unwrap();
        let ddl = relation_ddl(driver.as_ref(), &handle, "shape_child", &target, "table").await;
        (schema, ddl)
    });
    assert!(ddl.contains("CREATE TABLE") && ddl.contains("shape_child"));
    let detail = schema
        .columns
        .iter()
        .position(|column| column.name == "detail")
        .unwrap();
    let secondary = schema
        .indexes
        .iter()
        .position(|index| index.name == "shape_secondary")
        .unwrap();
    assert!(schema.columns[detail]
        .default_value
        .as_deref()
        .unwrap()
        .contains("default payload"));
    assert_eq!(schema.foreign_keys[0].columns, ["a", "b"]);
    assert_eq!(schema.foreign_keys[0].referenced_columns, ["a", "b"]);

    for include_actions in [false, true] {
        let schema = schema.clone();
        let expected = prior_project(&schema, ddl.clone(), include_actions);
        let type_ptr = schema.columns[detail].data_type.as_ptr();
        let default_ptr = schema.columns[detail]
            .default_value
            .as_ref()
            .unwrap()
            .as_ptr();
        let index_ptr = schema.indexes[secondary].columns.as_ptr();
        let fk_ptr = schema.foreign_keys[0].referenced_columns.as_ptr();
        let actual = project(schema, ddl.clone(), include_actions);
        assert_eq!(actual, expected);
        assert_eq!(actual.0.columns[detail].sql_type.as_ptr(), type_ptr);
        assert_eq!(
            actual.0.column_details[detail]
                .default_value
                .as_ref()
                .unwrap()
                .as_ptr(),
            default_ptr
        );
        assert_eq!(actual.0.indexes[secondary].columns.as_ptr(), index_ptr);
        assert_eq!(actual.0.foreign_keys[0].target_columns.as_ptr(), fk_ptr);
        assert_eq!(actual.0.primary_keys, ["id"]);
        if include_actions {
            assert_eq!(actual.1[0].key, actual.0.foreign_keys[0]);
            assert_eq!(actual.1[0].on_update.as_deref(), Some("CASCADE"));
            assert_eq!(actual.1[0].on_delete.as_deref(), Some("SET NULL"));
        } else {
            assert!(actual.1.is_empty());
        }
    }
}

#[test]
fn ownership_keeps_text_details_fallback_primary_keys_and_unknown_actions() {
    let schema = TableSchema {
        table_name: "shape_fixture".into(),
        columns: vec![ColumnSchema {
            name: "key".into(),
            data_type: "numeric(20, 6)".into(),
            nullable: false,
            default_value: None,
            comment: Some("comment length not elided".into()),
            is_primary_key: true,
            is_auto_increment: true,
        }],
        primary_keys: vec![],
        indexes: vec![IndexInfo {
            name: "primary_custom".into(),
            columns: vec!["key".into()],
            is_unique: true,
            is_primary: true,
            index_type: " \t".into(),
        }],
        foreign_keys: vec![ForeignKeyInfo {
            name: "fk_out".into(),
            columns: vec!["key".into()],
            referenced_table: "main.target".into(),
            referenced_columns: vec!["key".into()],
            on_delete: "unreported".into(),
            on_update: "  rEsTrIcT ".into(),
            deferrability: Default::default(),
        }],
        check_constraints: vec![],
        table_options: Default::default(),
    };
    let expected = prior_project(&schema, String::new(), true);
    let comment_ptr = schema.columns[0].comment.as_ref().unwrap().as_ptr();
    let actual = project(schema, String::new(), true);
    assert_eq!(actual, expected);
    assert_eq!(
        actual.0.column_details[0]
            .comment
            .as_ref()
            .unwrap()
            .as_ptr(),
        comment_ptr
    );
    assert_eq!(actual.0.primary_keys, ["key"]);
    assert_eq!(actual.0.primary_index_names, ["primary_custom"]);
    assert_eq!(actual.0.indexes[0].index_type, None);
    assert_eq!(actual.1[0].on_delete, None);
    assert_eq!(actual.1[0].on_update.as_deref(), Some("rEsTrIcT"));
}
