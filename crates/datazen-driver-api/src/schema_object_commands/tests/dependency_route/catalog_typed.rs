use super::*;
use crate::{schema_object_commands::list_schema_objects, DatabaseObject};

fn catalog() -> QueryResult {
    let row = |values: &[Option<&str>]| {
        values
            .iter()
            .map(|value| value.map(|text| Value::String(text.into())))
            .collect()
    };
    QueryResult {
        columns: ["schema", "name", "signature", "targetSchema", "targetName"]
            .into_iter()
            .map(super::super::col)
            .collect(),
        rows: vec![
            row(&[Some("qa"), Some("名称"), Some(""), None, None]),
            row(&[
                Some("qa"),
                Some("名称"),
                Some("integer"),
                Some("ns"),
                Some("rows"),
            ]),
            row(&[Some(" qa "), Some("literal space"), None, None, None]),
            row(&[Some("foreign"), Some("名称"), None, None, None]),
            row(&[None, Some("unqualified"), None, None, None]),
            row(&[Some("qa"), None, None, None, None]),
        ],
        rows_affected: None,
        execution_time_ms: 0,
    }
}

#[tokio::test]
async fn typed_list_preserves_the_wire_catalog_order_scope_and_routine_identity() {
    let all = json!([
        {"kind":"function","schema":"qa","name":"名称","signature":""},
        {"kind":"function","schema":"qa","name":"名称","signature":"integer","targetSchema":"ns","targetName":"rows"},
        {"kind":"function","schema":" qa ","name":"literal space"},
        {"kind":"function","schema":"foreign","name":"名称"},
        {"kind":"function","schema":null,"name":"unqualified"}
    ]);
    let routes: [(&str, Vec<Option<String>>); 2] = [
        ("postgresql", vec![Some("fixture".into())]),
        ("mysql", vec![]),
    ];
    for (db_type, databases) in routes {
        for (schema, expected) in [
            (None, all.clone()),
            (Some("qa"), json!([all[0], all[1]])),
            (Some(" qa "), json!([all[2]])),
            (Some("QA"), json!([])),
        ] {
            let typed_driver = TrackingDriver::for_type(db_type, [QueryReply::Catalog(catalog())]);
            let typed = list_schema_objects(
                &typed_driver,
                db_type,
                &handle(),
                ObjectKind::Function,
                Some("fixture"),
                schema,
            )
            .await
            .unwrap();
            assert_eq!(
                typed,
                serde_json::from_value::<Vec<DatabaseObject>>(expected.clone()).unwrap()
            );
            let wire_driver = TrackingDriver::for_type(db_type, [QueryReply::Catalog(catalog())]);
            let wire = execute_schema_object_command(
                &wire_driver,
                db_type,
                &handle(),
                "list_objects",
                json!({"kind":"FuNcTiOn","database":"fixture","schema":schema}),
            )
            .await
            .unwrap();
            assert_eq!(wire.data, json!({"objects":expected}));
            for driver in [&typed_driver, &wire_driver] {
                assert_eq!(driver.query_count(), 1);
                assert_eq!(driver.query_databases(), databases);
                assert_eq!(driver.queried_sql(), ["SELECT 'routing-test' AS name"]);
            }
        }
    }
}

#[tokio::test]
async fn typed_list_and_old_command_fail_closed_before_querying_invalid_schema() {
    let driver = TrackingDriver::for_type("postgresql", []);
    for (input, expected) in [
        (json!({"schema":false}), "kind is required"),
        (
            json!({"kind":"unknown","schema":false}),
            "Unknown object kind: unknown",
        ),
        (
            json!({"kind":"view","schema":false}),
            "schema must be a non-empty string or null",
        ),
        (
            json!({"kind":"view","schema":""}),
            "schema must be a non-empty string or null",
        ),
        (
            json!({"kind":"view","schema":"  \t"}),
            "schema must be a non-empty string or null",
        ),
    ] {
        let result =
            execute_schema_object_command(&driver, "postgresql", &handle(), "list_objects", input)
                .await;
        assert!(matches!(result, Err(DriverError::InvalidConfig(message)) if message == expected));
    }
    let result = list_schema_objects(
        &driver,
        "postgresql",
        &handle(),
        ObjectKind::View,
        None,
        Some(" "),
    )
    .await;
    assert!(
        matches!(result, Err(DriverError::InvalidConfig(message)) if message == "schema must be a non-empty string or null")
    );
    assert_eq!(driver.query_count(), 0);
}

#[tokio::test]
async fn typed_list_keeps_unavailable_provider_and_database_wire_fallback() {
    let mut driver = TrackingDriver::for_type("postgresql", []);
    driver.exposes_schema_objects = false;
    assert!(list_schema_objects(
        &driver,
        "postgresql",
        &handle(),
        ObjectKind::View,
        None,
        None
    )
    .await
    .unwrap()
    .is_empty());
    let wire = execute_schema_object_command(
        &driver,
        "postgresql",
        &handle(),
        "list_objects",
        json!({"kind":"view"}),
    )
    .await
    .unwrap();
    assert_eq!(wire.data, json!({"objects":[]}));
    assert_eq!(driver.query_count(), 0);

    let driver = TrackingDriver::for_type("postgresql", [QueryReply::Catalog(catalog())]);
    let wire = execute_schema_object_command(
        &driver,
        "postgresql",
        &handle(),
        "list_objects",
        json!({"kind":"function","database":999,"schema":"qa"}),
    )
    .await
    .unwrap();
    assert_eq!(wire.data["objects"].as_array().unwrap().len(), 2);
    assert_eq!(driver.query_databases(), [None]);
}

#[tokio::test]
async fn typed_list_propagates_query_and_shape_failures_without_empty_catalog_fallback() {
    for typed in [false, true] {
        for (reply, expected) in [
            (QueryReply::Error, "catalog unavailable"),
            (
                QueryReply::Catalog(QueryResult {
                    columns: vec![super::super::col("not_name")],
                    rows: vec![],
                    rows_affected: None,
                    execution_time_ms: 0,
                }),
                "Object list query missing name column",
            ),
        ] {
            let driver = TrackingDriver::for_type("postgresql", [reply]);
            let result = if typed {
                list_schema_objects(
                    &driver,
                    "postgresql",
                    &handle(),
                    ObjectKind::View,
                    None,
                    None,
                )
                .await
                .map(|_| ())
            } else {
                execute_schema_object_command(
                    &driver,
                    "postgresql",
                    &handle(),
                    "list_objects",
                    json!({"kind":"view"}),
                )
                .await
                .map(|_| ())
            };
            assert!(
                matches!(result, Err(DriverError::QueryFailed(message)) if message == expected)
            );
            assert_eq!(driver.query_count(), 1);
        }
    }
}
