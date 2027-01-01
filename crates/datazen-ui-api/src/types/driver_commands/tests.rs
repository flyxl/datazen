use super::*;

fn decode<T: serde::de::DeserializeOwned>(wire: serde_json::Value) -> T {
    serde_json::from_value(wire).unwrap_or_else(|error| panic!("wire decode failed: {error}"))
}

fn encode<T: serde::Serialize>(value: &T) -> serde_json::Value {
    serde_json::to_value(value).unwrap_or_else(|error| panic!("wire encode failed: {error}"))
}

#[test]
fn command_category_and_access_level_keep_the_react_literals() {
    let categories = [
        (CommandCategory::Query, "query"),
        (CommandCategory::Mutate, "mutate"),
        (CommandCategory::Admin, "admin"),
        (CommandCategory::Observe, "observe"),
        (CommandCategory::PubSub, "pubSub"),
        (CommandCategory::Stream, "stream"),
        (CommandCategory::Io, "io"),
    ];
    for (value, literal) in categories {
        assert_eq!(value.as_str(), literal);
        let parsed: CommandCategory = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
    let levels = [
        (CommandAccessLevel::Read, "read"),
        (CommandAccessLevel::Write, "write"),
        (CommandAccessLevel::HighRisk, "highRisk"),
    ];
    for (value, literal) in levels {
        assert_eq!(value.as_str(), literal);
        let parsed: CommandAccessLevel = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
}

#[test]
fn a_command_definition_round_trips_its_catalog_row() {
    let definition = DriverCommandDefinition {
        id: "export_csv".into(),
        name: "Export CSV".into(),
        description: Some("Streams a table as CSV".into()),
        input_schema: serde_json::json!({
            "type": "object",
            "properties": { "table": { "type": "string" } },
        }),
        output_schema: None,
        permissions: vec!["read".into()],
        metadata: DriverCommandMetadata {
            category: CommandCategory::Observe,
            risk: None,
            workflow: false,
            ui: true,
            deprecated: false,
            replaced_by: None,
            requires_connection: true,
            save_dialog: Some(DriverSaveDialogSpec {
                file_name_field: "fileName".into(),
                data_base64_field: "dataBase64".into(),
                filter_name: "CSV files".into(),
                extensions: vec!["csv".into()],
                result_path_field: "resultPath".into(),
            }),
        },
    };
    let wire = encode(&definition);
    assert_eq!(wire["id"], "export_csv");
    assert_eq!(wire["metadata"]["category"], "observe");
    assert_eq!(
        wire["metadata"]["saveDialog"]["dataBase64Field"],
        "dataBase64"
    );
    // `?: T | null` legs keep explicit nulls; plain `?:` stays absent.
    assert_eq!(wire["outputSchema"], serde_json::Value::Null);
    assert!(wire
        .get("metadata")
        .unwrap()
        .get("replacedBy")
        .unwrap()
        .is_null());
    let back: DriverCommandDefinition = decode(wire);
    assert_eq!(back, definition);
}
