use super::*;

#[test]
fn database_object_kind_keeps_the_react_literals() {
    let table = [
        (DatabaseObjectKind::Function, "function"),
        (DatabaseObjectKind::Procedure, "procedure"),
        (DatabaseObjectKind::Trigger, "trigger"),
        (DatabaseObjectKind::Sequence, "sequence"),
        (DatabaseObjectKind::Type, "type"),
    ];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
        let parsed: DatabaseObjectKind = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
}

#[test]
fn table_type_keeps_the_react_literals() {
    let table = [
        (TableType::Table, "table"),
        (TableType::View, "view"),
        (TableType::MaterializedView, "materializedView"),
        (TableType::SystemTable, "systemTable"),
    ];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
        let parsed: TableType = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
}

#[test]
fn foreign_key_deferrability_keeps_the_react_literals() {
    let table = [
        (ForeignKeyDeferrability::Unknown, "unknown"),
        (ForeignKeyDeferrability::NotDeferrable, "notDeferrable"),
        (
            ForeignKeyDeferrability::DeferrableInitiallyImmediate,
            "deferrableInitiallyImmediate",
        ),
        (
            ForeignKeyDeferrability::DeferrableInitiallyDeferred,
            "deferrableInitiallyDeferred",
        ),
    ];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
        let parsed: ForeignKeyDeferrability = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
}

#[test]
fn value_is_the_json_image_of_the_cell_union() {
    let cells: Vec<Value> = decode(serde_json::json!([
        "text",
        7,
        3.25,
        true,
        { "nested": [1, null] },
        [1, "two", null],
    ]));
    assert_eq!(cells.len(), 6);
    assert_eq!(cells[0], serde_json::json!("text"));
    assert_eq!(cells[1], serde_json::json!(7));
    assert_eq!(cells[2], serde_json::json!(3.25));
    assert_eq!(cells[3], serde_json::json!(true));
    assert_eq!(cells[4]["nested"][1], serde_json::Value::Null);
    assert_eq!(cells[5][2], serde_json::Value::Null);
}

#[test]
fn table_info_keeps_driver_api_null_on_the_wire() {
    let info = TableInfo {
        name: "users".into(),
        schema: None,
        table_type: TableType::View,
        row_count: None,
    };
    let wire = encode(&info);
    assert_eq!(
        wire,
        serde_json::json!({
            "name": "users",
            "schema": null,
            "tableType": "view",
            "rowCount": null,
        })
    );
    let from_nulls: TableInfo = decode(serde_json::json!({
        "name": "users",
        "schema": null,
        "tableType": "view",
        "rowCount": null,
    }));
    assert_eq!(from_nulls, info);
    let full: TableInfo = decode(serde_json::json!({
        "name": "users",
        "schema": "public",
        "tableType": "materializedView",
        "rowCount": 1_234_567,
    }));
    assert_eq!(full.schema.as_deref(), Some("public"));
    assert_eq!(full.row_count, Some(1_234_567));
    assert_eq!(full.table_type, TableType::MaterializedView);
    let sparse: TableInfo = decode(serde_json::json!({ "name": "t", "tableType": "table" }));
    assert_eq!(sparse.schema, None);
    assert_eq!(sparse.row_count, None);
}

#[test]
fn database_objects_and_privilege_grants_keep_nullable_schemas() {
    let object = DatabaseObject {
        kind: DatabaseObjectKind::Function,
        schema: None,
        name: "now".into(),
        signature: None,
        target_schema: None,
        target_name: None,
    };
    let wire = encode(&object);
    assert_eq!(
        wire,
        serde_json::json!({ "kind": "function", "schema": null, "name": "now" })
    );
    let back: DatabaseObject = decode(wire);
    assert_eq!(back, object);

    let routine = DatabaseObject {
        schema: Some("public".into()),
        signature: Some("(integer, text)".into()),
        target_schema: None,
        target_name: None,
        ..object
    };
    let wire = encode(&routine);
    assert_eq!(wire["schema"], "public");
    assert_eq!(wire["signature"], "(integer, text)");
    assert!(wire.get("targetSchema").is_none());
    let back: DatabaseObject = decode(wire);
    assert_eq!(back, routine);
    let trigger = DatabaseObject {
        kind: DatabaseObjectKind::Trigger,
        target_schema: Some("public".into()),
        target_name: Some("users".into()),
        ..routine
    };
    let wire = encode(&trigger);
    assert_eq!(wire["targetSchema"], "public");
    assert_eq!(wire["targetName"], "users");
    let back: DatabaseObject = decode(wire);
    assert_eq!(back, trigger);

    let grant = PrivilegeGrant {
        grantee: "app".into(),
        object_schema: None,
        object_name: "users".into(),
        privilege: "SELECT".into(),
    };
    let wire = encode(&grant);
    assert_eq!(
        wire,
        serde_json::json!({
            "grantee": "app",
            "objectSchema": null,
            "objectName": "users",
            "privilege": "SELECT",
        })
    );
    let back: PrivilegeGrant = decode(wire);
    assert_eq!(back, grant);
}

#[test]
fn column_schema_mixes_the_two_optionality_families() {
    let column = ColumnSchema {
        name: "id".into(),
        data_type: "integer".into(),
        nullable: false,
        default_value: None,
        is_primary_key: None,
        is_auto_increment: None,
        comment: None,
    };
    let wire = encode(&column);
    assert_eq!(
        wire,
        serde_json::json!({
            "name": "id",
            "dataType": "integer",
            "nullable": false,
            "defaultValue": null,
        })
    );
    let full = ColumnSchema {
        default_value: Some("nextval('s')".into()),
        is_primary_key: Some(true),
        is_auto_increment: Some(false),
        comment: Some("the key".into()),
        ..column
    };
    let wire = encode(&full);
    assert_eq!(wire["defaultValue"], "nextval('s')");
    assert_eq!(wire["isPrimaryKey"], true);
    assert_eq!(wire["isAutoIncrement"], false);
    assert_eq!(wire["comment"], "the key");
    let back: ColumnSchema = decode(wire);
    assert_eq!(back, full);
}

#[test]
fn index_info_round_trips_with_an_optional_index_type() {
    let index = IndexInfo {
        name: "users_pkey".into(),
        columns: vec!["id".into()],
        is_unique: true,
        is_primary: true,
        index_type: None,
    };
    let wire = encode(&index);
    assert_eq!(
        wire,
        serde_json::json!({
            "name": "users_pkey",
            "columns": ["id"],
            "isUnique": true,
            "isPrimary": true,
        })
    );
    let typed = IndexInfo {
        index_type: Some("btree".into()),
        ..index
    };
    assert_eq!(encode(&typed)["indexType"], "btree");
    let back: IndexInfo = decode(encode(&typed));
    assert_eq!(back, typed);
}

#[test]
fn foreign_key_info_and_table_schema_round_trip() {
    let fk = ForeignKeyInfo {
        name: "orders_user_fk".into(),
        columns: vec!["user_id".into()],
        referenced_table: "users".into(),
        referenced_columns: vec!["id".into()],
        on_update: None,
        on_delete: Some("CASCADE".into()),
        deferrability: Some(ForeignKeyDeferrability::DeferrableInitiallyDeferred),
    };
    let wire = encode(&fk);
    assert_eq!(wire["referencedTable"], "users");
    assert_eq!(wire["onDelete"], "CASCADE");
    assert_eq!(wire["deferrability"], "deferrableInitiallyDeferred");
    assert!(wire.get("onUpdate").is_none());
    let back: ForeignKeyInfo = decode(wire);
    assert_eq!(back, fk);

    let schema = TableSchema {
        table_name: "orders".into(),
        columns: vec![ColumnSchema {
            name: "id".into(),
            data_type: "integer".into(),
            nullable: false,
            default_value: None,
            is_primary_key: Some(true),
            is_auto_increment: None,
            comment: None,
        }],
        primary_keys: vec!["id".into()],
        indexes: Vec::new(),
        foreign_keys: vec![fk],
    };
    let wire = encode(&schema);
    assert_eq!(wire["tableName"], "orders");
    assert_eq!(wire["primaryKeys"], serde_json::json!(["id"]));
    assert_eq!(wire["columns"][0]["isPrimaryKey"], true);
    let back: TableSchema = decode(wire);
    assert_eq!(back, schema);
}

#[test]
fn foreign_key_target_resolution_carries_values_and_nulls() {
    let resolution = ForeignKeyTargetResolution {
        target: ForeignKeyTargetRef {
            database: "app".into(),
            schema: None,
            table: "users".into(),
            columns: vec!["id".into()],
            data_types: vec!["integer".into()],
            primary_keys: vec!["id".into()],
            unique: true,
            candidate_limit: 50,
        },
        exists: true,
        candidates: vec![
            vec![Some(serde_json::json!(7)), None],
            vec![Some(serde_json::json!("seven")), None],
        ],
        truncated: false,
    };
    let wire = encode(&resolution);
    assert_eq!(wire["target"]["schema"], serde_json::Value::Null);
    assert_eq!(wire["target"]["candidateLimit"], 50);
    assert_eq!(wire["candidates"][0][0], 7);
    assert_eq!(wire["candidates"][0][1], serde_json::Value::Null);
    assert_eq!(wire["candidates"][1][0], "seven");
    assert_eq!(wire["truncated"], false);
    let back: ForeignKeyTargetResolution = decode(wire);
    assert_eq!(back, resolution);
}

#[test]
fn resolve_foreign_key_targets_requests_pin_their_two_state_filters() {
    let request = ResolveForeignKeyTargetsRequest {
        db_session_id: "s1".into(),
        database: None,
        schema: None,
        table: "orders".into(),
        qualified_table: None,
        columns: vec!["user_id".into()],
        constraint_name: None,
        values: vec![serde_json::json!(7), serde_json::json!("seven")],
        limit: None,
    };
    let wire = encode(&request);
    assert_eq!(
        wire,
        serde_json::json!({
            "dbSessionId": "s1",
            "database": null,
            "schema": null,
            "table": "orders",
            "qualifiedTable": null,
            "columns": ["user_id"],
            "constraintName": null,
            "values": [7, "seven"],
        })
    );
    assert!(wire.get("limit").is_none());
    let back: ResolveForeignKeyTargetsRequest = decode(wire);
    assert_eq!(back, request);
    let with_limit = ResolveForeignKeyTargetsRequest {
        limit: Some(25),
        ..request.clone()
    };
    assert_eq!(encode(&with_limit)["limit"], 25);
}

#[test]
fn explain_plans_recurse_and_keep_their_optional_numbers() {
    let leaf = ExplainPlanNode {
        id: "2".into(),
        label: "Seq Scan".into(),
        cost: None,
        rows: Some(12),
        details: vec![ExplainPlanDetail {
            key: "rows".into(),
            value: "12".into(),
        }],
        children: Vec::new(),
    };
    let root = ExplainPlanNode {
        id: "1".into(),
        label: "Aggregate".into(),
        cost: Some(24.5),
        rows: Some(1),
        details: Vec::new(),
        children: vec![leaf],
    };
    let wire = encode(&root);
    assert_eq!(wire["cost"], 24.5);
    assert_eq!(wire["rows"], 1);
    assert!(wire["children"][0].get("cost").is_none());
    assert_eq!(wire["children"][0]["rows"], 12);
    assert_eq!(wire["children"][0]["details"][0]["key"], "rows");
    let back: ExplainPlanNode = decode(wire);
    assert_eq!(back, root);

    let result = ExplainResult {
        plan_text: "Aggregate  (cost=24.50..24.51 rows=1)".into(),
        plan_json: Some(serde_json::json!({ "Plan": { "Node Type": "Aggregate" } })),
        plan_tree: Some(root),
        total_cost: None,
        estimated_rows: None,
    };
    let wire = encode(&result);
    assert_eq!(wire["planText"], "Aggregate  (cost=24.50..24.51 rows=1)");
    assert_eq!(wire["planJson"]["Plan"]["Node Type"], "Aggregate");
    assert_eq!(wire["planTree"]["children"][0]["rows"], 12);
    assert!(wire.get("totalCost").is_none());
    assert!(wire.get("estimatedRows").is_none());
    let back: ExplainResult = decode(wire);
    assert_eq!(back, result);
}

#[test]
fn query_history_entries_pin_their_widths_and_two_states() {
    let entry = QueryHistoryEntry {
        id: "q1".into(),
        connection_id: "c1".into(),
        database: "app".into(),
        schema: None,
        sql: "SELECT 1".into(),
        executed_at: "2026-01-02T03:04:05Z".into(),
        execution_time_ms: 4_000_000_000,
        rows_affected: None,
        success: true,
        error_message: None,
    };
    let wire = encode(&entry);
    let wide_ms = 4_000_000_000u64;
    assert_eq!(
        wire,
        serde_json::json!({
            "id": "q1",
            "connectionId": "c1",
            "database": "app",
            "schema": null,
            "sql": "SELECT 1",
            "executedAt": "2026-01-02T03:04:05Z",
            "executionTimeMs": wide_ms,
            "success": true,
        })
    );
    assert!(wire.get("rowsAffected").is_none());
    assert!(wire.get("errorMessage").is_none());
    let back: QueryHistoryEntry = decode(wire);
    assert_eq!(back, entry);
    let failed = QueryHistoryEntry {
        schema: Some("public".into()),
        rows_affected: Some(0),
        success: false,
        error_message: Some("relation missing".into()),
        ..entry
    };
    let wire = encode(&failed);
    assert_eq!(wire["schema"], "public");
    assert_eq!(wire["rowsAffected"], 0);
    assert_eq!(wire["errorMessage"], "relation missing");
    let back: QueryHistoryEntry = decode(wire);
    assert_eq!(back, failed);
}

#[test]
fn context_entries_recurse_and_keep_their_optional_size() {
    let entry = ContextEntry {
        name: "src".into(),
        path: "/p/src".into(),
        is_dir: true,
        size: None,
        children: Some(vec![ContextEntry {
            name: "main.sql".into(),
            path: "/p/src/main.sql".into(),
            is_dir: false,
            size: Some(128),
            children: None,
        }]),
    };
    let wire = encode(&entry);
    assert_eq!(wire["isDir"], true);
    assert!(wire.get("size").is_none());
    assert_eq!(wire["children"][0]["size"], 128);
    assert!(wire["children"][0].get("children").is_none());
    let back: ContextEntry = decode(wire);
    assert_eq!(back, entry);
}

#[test]
fn query_tool_and_ui_catalog_share_the_same_kind_and_preserve_wire_identity() {
    use crate::native_query_tool_metadata::RelationKind;
    let kinds: [RelationKind; 4] = [
        TableType::Table,
        TableType::View,
        TableType::MaterializedView,
        TableType::SystemTable,
    ];
    let mut sorted = [kinds[3], kinds[1], kinds[2], kinds[0]];
    sorted.sort();
    assert_eq!(sorted, kinds);
    for (kind, literal) in kinds.into_iter().zip(["table", "view", "materializedView", "systemTable"]) {
        let canonical: datazen_sql::schema::TableType = kind;
        for count in [None, Some(i64::MIN), Some(i64::MAX)] {
            let row: datazen_sql::schema::TableInfo = TableInfo {
                name: "literal.dot".into(),
                schema: None,
                table_type: canonical,
                row_count: count,
            };
            let original: crate::types::TableInfo = row;
            let wire = encode(&original);
            assert_eq!(wire, serde_json::json!({
                "name":"literal.dot", "schema":null, "tableType":literal, "rowCount":count,
            }));
            let back: TableInfo = decode(wire);
            assert_eq!(back, original);
        }
    }
    let minimal: TableInfo = decode(serde_json::json!({"name":"t","tableType":"table","unknown":7}));
    assert_eq!(minimal.schema, None);
    assert_eq!(minimal.row_count, None);
    assert!(serde_json::from_value::<TableInfo>(serde_json::json!({"name":"t","tableType":"unknown"})).is_err());
}
