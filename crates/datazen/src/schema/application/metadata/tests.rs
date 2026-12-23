use super::{command_definitions, execute_on_runtime_resource, is_metadata_command};
use datazen_driver_api::mock_driver::{MockDriver, MockDriverOptions};
use datazen_driver_api::{ConnectionHandle, DatabaseDriver, TableInfo, TableType};
use serde_json::json;
use std::sync::Arc;

#[tokio::test]
async fn runtime_schema_catalog_commands_return_typed_results() {
    let driver = MockDriver::new(
        "redis",
        MockDriverOptions {
            databases: vec!["db0".into(), "db2".into()],
            tables: vec![TableInfo {
                name: "db0:key".into(),
                schema: Some("db0".into()),
                table_type: TableType::Table,
                row_count: None,
            }],
            ..Default::default()
        },
    );
    let driver: Arc<dyn DatabaseDriver> = driver;
    let handle = ConnectionHandle {
        id: "session".into(),
        pool_id: "pool".into(),
    };

    let databases =
        execute_on_runtime_resource(Arc::clone(&driver), &handle, "list_databases", json!({}))
            .await
            .expect("database discovery should return its typed payload");
    assert_eq!(databases.data, json!({"databases":["db0", "db2"]}));

    let tables = execute_on_runtime_resource(
        Arc::clone(&driver),
        &handle,
        "list_tables",
        json!({"database":"db0", "schema":null}),
    )
    .await
    .expect("table discovery should return its typed payload");
    assert_eq!(tables.data["tables"][0]["name"], "db0:key");

    let schema = execute_on_runtime_resource(
        driver,
        &handle,
        "get_table_schema",
        json!({"database":"db0", "schema":null, "table":"db0:key"}),
    )
    .await
    .expect("table schema discovery should return its typed payload");
    assert_eq!(schema.data["schema"]["tableName"], "db0:key");
}

#[test]
fn schema_catalog_commands_are_runtime_metadata_and_keep_their_canonical_definitions() {
    let definitions = command_definitions();
    for command in ["list_databases", "list_tables", "get_table_schema"] {
        assert!(
            is_metadata_command(command),
            "{command} must use typed metadata output"
        );
        assert_eq!(
            definitions
                .iter()
                .filter(|definition| definition.id == command)
                .count(),
            1,
            "{command} must keep one canonical command definition"
        );
    }
}
