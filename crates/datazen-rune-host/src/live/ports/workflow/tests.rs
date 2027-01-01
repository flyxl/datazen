use super::workflow_command_definition;
use crate::{live::LiveAdapter, FileConnectionRepository};
use datazen::execution::application::command_policy::discovery_definitions;
use datazen_ui_api::DriverCommandDefinition;
use serde_json::json;
use std::sync::Arc;

#[test]
fn typed_command_catalog_preserves_the_old_wire_projection_and_moves_real_schemas() {
    let registry = crate::live::host_registry();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let driver = runtime.block_on(registry.get(&"sqlite".into())).unwrap();
    let mut defs = discovery_definitions(driver.as_ref());
    // Cover every enum/default and the optional I/O presentation, including
    // combinations not all present in the SQLite discovery list.
    for (category, risk) in [
        ("query", None),
        ("mutate", Some("write")),
        ("admin", Some("highRisk")),
        ("observe", Some("read")),
        ("pubSub", None),
        ("stream", Some("read")),
        ("io", Some("highRisk")),
    ] {
        defs.push(
            serde_json::from_value(json!({
                "id": format!("fixture.{category}"),
                "name": "Typed scope",
                "inputSchema": {"title": "Existing heap-owned schema", "type": "object"},
                "outputSchema": {"type": "null"},
                "permissions": ["fixture.scope"],
                "metadata": {
                    "category": category, "risk": risk, "workflow": false, "ui": false,
                    "deprecated": true, "replacedBy": "fixture.successor",
                    "requiresConnection": false, "saveDialog": {
                        "fileNameField": "name", "dataBase64Field": "contents",
                        "filterName": "example", "extensions": ["txt"], "resultPathField": "path"
                    }
                }
            }))
            .unwrap(),
        );
    }
    defs.push(
        serde_json::from_value(json!({
            "id": "fixture.defaults", "name": "Default scope", "inputSchema": {}
        }))
        .unwrap(),
    );
    let expected: Vec<DriverCommandDefinition> =
        serde_json::from_value(serde_json::to_value(&defs).unwrap()).unwrap();
    assert!(expected.iter().any(|definition| definition.id == "query"));
    let pointers = |value: &serde_json::Value| {
        value
            .get("title")
            .and_then(serde_json::Value::as_str)
            .map(str::as_ptr)
    };
    let addresses: Vec<_> = defs.iter().map(|row| pointers(&row.input_schema)).collect();
    assert!(addresses.iter().flatten().count() >= 7);
    let actual: Vec<_> = defs.into_iter().map(workflow_command_definition).collect();
    assert_eq!(
        actual, expected,
        "permissions, schemas, enum tags and defaults"
    );
    assert_eq!(
        serde_json::to_vec(&actual).unwrap(),
        serde_json::to_vec(&expected).unwrap(),
        "existing DTO wire bytes including schema field order"
    );
    assert_eq!(
        actual
            .iter()
            .map(|row| pointers(&row.input_schema))
            .collect::<Vec<_>>(),
        addresses,
        "the input schemas were moved, not cloned"
    );
}

#[test]
fn two_real_saved_profiles_borrow_one_catalog_without_opening_their_databases() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("connections.json");
    let db_a = dir.path().join("unused-a.sqlite");
    let db_b = dir.path().join("unused-b.sqlite");
    let record = |id: &str, database: &std::path::Path| {
        json!({
            "id": id, "name": format!("Catalog {id}"),
            "databaseType": "sqlite", "database": database,
            "connectionTimeout": 30, "maxPoolSize": 4,
        })
    };
    let saved = serde_json::to_vec(&json!({
        "connections": [record("a", &db_a), record("b", &db_b)]
    }))
    .unwrap();
    std::fs::write(&settings, &saved).unwrap();
    let repository = Arc::new(FileConnectionRepository::open(&settings).unwrap());
    let adapter = LiveAdapter::with_file_repository(repository, dir.path());
    let mut state = datazen_ui::start_shared_app_state(Some(Box::new(adapter)));
    state.reload_workflow_connections();
    let definitions = state.workflow_form_slots().commands;
    let a = definitions(&state, "a");
    let b = definitions(&state, "b");
    assert!(a.iter().any(|row| row.id == "query"));
    assert!(
        std::ptr::eq(a, b),
        "same physical catalog for both profiles"
    );
    assert!(definitions(&state, "missing/retired").is_empty());
    assert_eq!(state.workflow_form_commands.len(), 2);
    let first = &state.workflow_form_commands["a"];
    assert_eq!(
        std::rc::Rc::strong_count(first),
        2,
        "only the two live profile handles remain"
    );
    assert!(
        !db_a.exists() && !db_b.exists(),
        "discovery cannot open a database"
    );
    assert_eq!(std::fs::read(&settings).unwrap(), saved);
}
