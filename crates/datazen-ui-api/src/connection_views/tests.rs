use super::*;

/// A host that answers only what React requires every host to answer.
#[derive(Default)]
struct MinimalHost {
    log: Vec<String>,
    opens: bool,
}

impl ConnectionViewActions for MinimalHost {
    fn new_query(
        &mut self,
        initial_sql: Option<&str>,
        context: Option<&NewQueryContext>,
        title: Option<&str>,
    ) -> bool {
        self.log.push(format!(
            "newQuery({:?}, db={:?}, title={:?})",
            initial_sql,
            context.map(|c| c.database.as_str()),
            title
        ));
        self.opens
    }

    fn open_er_diagram(&mut self, focus_table: Option<&str>, database: Option<&str>) {
        self.log
            .push(format!("openErDiagram({:?}, {:?})", focus_table, database));
    }

    fn refresh(&mut self) {
        self.log.push("refresh".into());
    }
}

#[test]
fn the_required_actions_reach_the_host() {
    let mut host = MinimalHost {
        log: Vec::new(),
        opens: true,
    };
    let ctx = NewQueryContext {
        database: "shop".into(),
        schema: None,
    };
    assert!(
        host.new_query(Some("select 1"), Some(&ctx), Some("scratch")),
        "the host's own answer comes back"
    );
    host.open_er_diagram(Some("orders"), Some("shop"));
    host.refresh();
    assert_eq!(
        host.log,
        vec![
            "newQuery(Some(\"select 1\"), db=Some(\"shop\"), title=Some(\"scratch\"))".to_owned(),
            "openErDiagram(Some(\"orders\"), Some(\"shop\"))".to_owned(),
            "refresh".to_owned(),
        ]
    );
}

#[test]
fn an_unwired_optional_action_is_a_no_op_like_the_react_optional_chaining() {
    // React: `actions.openSqlFile?.()` on a host that provides nothing —
    // nothing happens. The default bodies here are the same nothing.
    let mut host = MinimalHost::default();
    host.open_sql_file();
    host.create_table();
    host.open_create_database();
    host.open_create_schema();
    host.open_create_user();
    host.open_query_history();
    host.open_table_structure("orders");
    let target = ConnectionOpenTarget {
        connection_id: "c1".into(),
        db_session_id: "s1".into(),
        connection_name: "Prod".into(),
        database_type: "mysql".into(),
    };
    host.open_server_status(Some(&target));
    host.open_process_list(None);
    host.open_object(ObjectKind::Trigger, "t", None, None, None, None, None);
    let table = TableContextInput {
        connection_id: "c1".into(),
        db_session_id: "s1".into(),
        database_type: "mysql".into(),
        database: "shop".into(),
        schema: None,
        table_name: Some("orders".into()),
        table_schema: None,
        view_name: None,
        view_schema: None,
        object_type: None,
        name: None,
    };
    host.open_table_action(&table, TableSqlActionKind::Insert);
    assert!(
        host.log.is_empty(),
        "the optional actions left the host untouched: {:?}",
        host.log
    );
    assert!(
        !host.new_query(None, None, None),
        "the required surface still answers with the host's own flag"
    );
    assert_eq!(host.log.len(), 1);
}

#[test]
fn table_sql_action_kinds_keep_the_react_literals() {
    assert_eq!(TableSqlActionKind::OpenData.as_str(), "openData");
    assert_eq!(TableSqlActionKind::Select.as_str(), "select");
    assert_eq!(TableSqlActionKind::Insert.as_str(), "insert");
    assert_eq!(TableSqlActionKind::Update.as_str(), "update");
    assert_eq!(TableSqlActionKind::Ddl.as_str(), "ddl");
}

#[test]
fn object_kinds_keep_the_react_literals() {
    assert_eq!(ObjectKind::Function.as_str(), "function");
    assert_eq!(ObjectKind::Procedure.as_str(), "procedure");
    assert_eq!(ObjectKind::Trigger.as_str(), "trigger");
    assert_eq!(ObjectKind::Sequence.as_str(), "sequence");
    assert_eq!(ObjectKind::Type.as_str(), "type");
}

#[test]
fn optional_fields_map_onto_option_like_the_react_contract() {
    let payload = NodeContextMenuPayload {
        kind: "table".into(),
        name: "orders".into(),
        x: 612.0,
        y: 352.0,
        schema: Some("public".into()),
    };
    assert_eq!(payload.schema.as_deref(), Some("public"));
    let bare = NodeContextMenuPayload {
        schema: None,
        ..payload.clone()
    };
    assert_eq!(bare.schema, None);
    assert_eq!(bare.x, 612.0);

    let props = ConnectionViewProps {
        panel_id: "p-1".into(),
        db_session_id: "session-9".into(),
        connection_id: "c1".into(),
        connection_name: "Prod".into(),
        database_type: "postgres".into(),
        initial_database: Some("shop".into()),
        hide_sidebar: Some(true),
        is_active: None,
    };
    // Unset optionals stay unset rather than collapsing to a default.
    assert_eq!(props.is_active, None);
    assert_eq!(props.hide_sidebar, Some(true));
    assert_eq!(props.panel_id, "p-1");
}
