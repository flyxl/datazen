use super::redis_command_definitions;

#[test]
fn monitor_command_schemas_leave_session_id_in_the_ipc_envelope() {
    let definitions = redis_command_definitions();

    for (id, required) in [
        ("monitor_start", Vec::<&str>::new()),
        ("monitor_stop", vec!["monitorId"]),
        ("monitor_get_buffer", vec!["monitorId"]),
    ] {
        let definition = definitions
            .iter()
            .find(|definition| definition.id == id)
            .unwrap_or_else(|| panic!("'{id}' must be registered"));
        let properties = &definition.input_schema["properties"];
        assert!(
            properties.get("dbSessionId").is_none(),
            "{id} receives dbSessionId from the IPC envelope, not command input"
        );
        let required_values = definition.input_schema["required"]
            .as_array()
            .unwrap_or_else(|| panic!("'{id}' must declare a required array"));
        let required_values: Vec<&str> = required_values
            .iter()
            .filter_map(serde_json::Value::as_str)
            .collect();
        assert_eq!(required_values, required, "required input drifted for {id}");
    }
}
