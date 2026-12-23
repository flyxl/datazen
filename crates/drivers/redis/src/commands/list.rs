//! Redis list command definitions.

use datazen_driver_api::DriverCommandDefinition;

pub(super) fn range() -> DriverCommandDefinition {
    super::cmd(
        "list_range",
        "List range",
        "Read list elements with LRANGE",
        "redis:allow-info",
        super::object_schema(
            serde_json::json!({
                "dbIndex": { "type": "integer", "minimum": 0 },
                "key": { "type": "string" },
                "start": { "type": "integer" },
                "stop": { "type": "integer" }
            }),
            &["key", "start", "stop"],
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::range;
    use datazen_driver_api::CommandCategory;

    #[test]
    fn list_range_is_registered_as_read_only_observation() {
        let definition = range();

        assert_eq!(definition.id, "list_range");
        assert_eq!(
            definition.permissions,
            vec![String::from("redis:allow-info")]
        );
        assert_eq!(definition.metadata.category, CommandCategory::Observe);
        assert_eq!(
            definition.input_schema["required"],
            serde_json::json!(["key", "start", "stop"])
        );
        assert_eq!(
            definition.input_schema["properties"]["start"]["type"],
            "integer"
        );
        assert_eq!(
            definition.input_schema["properties"]["stop"]["type"],
            "integer"
        );
    }
}
