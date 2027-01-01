use super::*;

#[test]
fn reused_workspace_sql_file_config_preserves_the_exact_catalog_endpoint_keys() {
    let registry = crate::live::host_registry();
    for engine in ["postgresql", "mysql"] {
        let driver = futures_executor::block_on(registry.get(&engine.to_owned())).unwrap();
        let databases = [
            "catalog one".into(),
            "catalog.two".into(),
            "catalog new".into(),
        ];
        for schema in [None, Some("   "), Some(" app_scope ")] {
            let configured: ConnectionConfig = serde_json::from_value(serde_json::json!({
                "id": "disposable-profile", "name": "disposable", "databaseType": engine,
                "host": "127.0.0.1", "port": 25432,
                "database": "profile-default", "schema": schema,
                "username": "fictional", "password": "test value, not a credential",
                "options": {"opaque": {"synthetic": [false, null, "text"]}},
            }))
            .unwrap();
            // Preserve the previous independent-by-catalog-entry policy as
            // the oracle, not a copy of the new reusable projection.
            let expected: HashMap<_, _> = databases
                .iter()
                .map(|database: &String| {
                    let mut endpoint = configured.clone();
                    endpoint.database = Some(database.clone());
                    endpoint.schema = datazen::services::schema_scope::metadata_schema(
                        driver.as_ref(),
                        None,
                        None,
                        endpoint.schema.as_deref(),
                    );
                    let identity = datazen::services::migration_endpoint::checked_identify(
                        &endpoint,
                        driver.as_ref(),
                    )
                    .unwrap();
                    (database.clone(), identity.service_key)
                })
                .collect();
            let projected =
                workspace_sql_file_service_keys(configured, &databases, driver.as_ref());
            assert_eq!(projected, expected);
            assert!(!projected.contains_key("profile-default"));
            assert_eq!(
                projected
                    .values()
                    .collect::<std::collections::HashSet<_>>()
                    .len(),
                3
            );
        }
    }
}
