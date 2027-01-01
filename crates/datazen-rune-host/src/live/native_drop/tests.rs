use super::*;
use datazen_driver_api::{
    execute_command_definition,
    mock_driver::{MockDriver, MockDriverOptions},
};
use datazen_ui_api::{NativeQueryDatabase, QueryDatabaseContext};

fn fixture() -> (Mutex<LiveSession>, NativeQueryToolTarget) {
    let mut database = execute_command_definition();
    database.id = "drop_database".into();
    database.metadata.ui = true;
    database.input_schema = json!({"type":"object","required":["name"],
        "properties":{"name":{"type":"string"}},"additionalProperties":false});
    let mut schema = database.clone();
    schema.id = "drop_schema".into();
    schema.input_schema["properties"]["database"] = json!({"type":"string"});
    schema.input_schema["properties"]["cascade"] = json!({"type":"boolean"});
    let driver = MockDriver::new(
        "example",
        MockDriverOptions {
            extra_commands: vec![database, schema],
            ..Default::default()
        },
    );
    let current = NativeQueryDatabase {
        connection_id: "conn".into(),
        database: "active".into(),
    };
    let choices = vec!["active".into(), "other".into()];
    let live = LiveSession {
        driver: Some(driver),
        handle: Some(ConnectionHandle {
            id: "h".into(),
            pool_id: "first".into(),
        }),
        connection: Some(current.connection_id.clone()),
        database: Some(current.database.clone()),
        dashboard_databases: choices.clone(),
        query_databases: Some(QueryDatabaseContext {
            current: current.clone(),
            choices,
        }),
        ..Default::default()
    };
    let target = NativeQueryToolTarget {
        live_generation: live.generation,
        current,
        engine: "example".into(),
        connection_read_only: false,
    };
    (Mutex::new(live), target)
}

#[test]
fn schema_and_database_bind_distinct_commands_and_inputs() {
    let (live, target) = fixture();
    let owner = QueuedSqlAdmission::capture(&live);
    let database = DropObject::Database
        .prepare(&live, &target, "other", Some(&owner))
        .unwrap();
    assert_eq!(database.command, "drop_database");
    assert_eq!(database.input, json!({"name":"other"}));
    let schema = DropObject::Schema("sales")
        .prepare(&live, &target, "other", Some(&owner))
        .unwrap();
    assert_eq!(schema.command, "drop_schema");
    assert_eq!(
        schema.input,
        json!({"name":"sales","database":"other","cascade":true})
    );
    for name in ["", "  ", "information_schema", "pg_temp"] {
        assert!(!DropObject::Schema(name).available(&live, &target, "other"));
    }
}

#[test]
fn both_drops_reject_unknown_databases_read_only_and_replaced_pools() {
    let (live, mut target) = fixture();
    for action in [DropObject::Database, DropObject::Schema("sales")] {
        assert!(!action.available(&live, &target, "missing"));
        target.connection_read_only = true;
        assert!(!action.available(&live, &target, "other"));
        target.connection_read_only = false;
        live.lock().unwrap().read_only = true;
        assert!(!action.available(&live, &target, "other"));
        live.lock().unwrap().read_only = false;
        let owner = QueuedSqlAdmission::capture(&live);
        live.lock()
            .unwrap()
            .handle
            .as_mut()
            .unwrap()
            .pool_id
            .push('x');
        assert!(action.available(&live, &target, "other"));
        assert!(matches!(
            action.prepare(&live, &target, "other", Some(&owner)),
            Err(CHANGED)
        ));
    }
}

#[test]
fn only_the_originating_session_follows_the_catalog_fallback() {
    let (live, mut target) = fixture();
    let mut session = live.lock().unwrap();
    target.live_generation += 1;
    remove_database(&mut session, &target, "active");
    assert_eq!(session.dashboard_databases, ["active", "other"]);
    target.live_generation -= 1;
    remove_database(&mut session, &target, "active");
    assert_eq!(session.database.as_deref(), Some("other"));
    let context = session.query_databases.as_ref().unwrap();
    assert_eq!(context.current.database, "other");
    assert_eq!(context.choices, ["other"]);
    assert_eq!(
        reconnect_database(&session, "conn", "active").as_deref(),
        Some("other")
    );
    target.current.database = "other".into();
    remove_database(&mut session, &target, "other");
    assert!(session.database.is_none() && session.query_databases.is_none());
}
