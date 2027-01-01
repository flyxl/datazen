use super::*;

#[tokio::test]
#[ignore = "requires a fresh isolated local PostgreSQL Data Sync fixture"]
async fn restart_recovers_only_exact_postgres_database_and_schema_without_writes() {
    use datazen_driver_api::Value;
    let port: u16 = std::env::var("DATAZEN_SYNC_SCOPE_TEST_PG_PORT")
        .expect("isolated fixture port")
        .parse()
        .expect("TCP port");
    let directory = tempfile::tempdir().unwrap();
    let repo = Arc::new(
        FileConnectionRepository::open(&directory.path().join("connections.json")).unwrap(),
    );
    let service = ConnectionService::new(repo);
    let registry = host_registry();
    let driver = registry.get(&"postgresql".into()).await.unwrap();

    let mut endpoints = Vec::new();
    let mut configs = Vec::new();
    for (id, database, schema, read_only) in [
        ("source", "datazen_sync_actual", "qa_source", true),
        (
            "target",
            "datazen_sync_destination",
            "qa_selected_target",
            false,
        ),
    ] {
        // Both profiles default to a different database. The isolated marker
        // is checked before using either profile or verifying selected scopes.
        let config: ConnectionConfig = serde_json::from_value(serde_json::json!({
            "id": id, "name": id, "databaseType": "postgresql",
            "database": "datazen_sync_default",
            "schema": "public", "host": "127.0.0.1", "port": port,
            "username": "datazen_e2e",
            "password": std::env::var("DATAZEN_SYNC_SCOPE_TEST_PG_PASSWORD").ok(),
            "readOnly": read_only,
        }))
        .unwrap();
        let handle = driver.connect(&config).await.unwrap();
        let marker = driver
            .query(&handle, "SELECT marker FROM public.rune_e2e_fixture")
            .await
            .unwrap();
        assert_eq!(
            marker.rows,
            [vec![Some(Value::String(
                "datazen-sync-scope-fixture".into()
            ))]]
        );
        driver.disconnect(handle).await.unwrap();
        service
            .save(&crate::host_connection_scope(), config.clone())
            .await
            .unwrap();
        let scope = NativeSqlScope {
            engine: "postgresql".into(),
            database: database.into(),
            schema: Some(schema.into()),
        };
        let catalog = super::super::super::compare::catalog(
            &service,
            &registry,
            TransferChoice {
                connection_id: id.into(),
                requested_scope: Some(scope.clone()),
                table: Some("records".into()),
            },
        )
        .await
        .unwrap();
        assert_eq!(catalog.sql_scope.as_ref(), Some(&scope));
        endpoints.push(TransferEndpoint {
            explicit_scope: true,
            connection_id: id.into(),
            table: "records".into(),
            identity: catalog.identity,
            sql_scope: catalog.sql_scope,
        });
        configs.push(config);
    }
    let [source, destination] = endpoints.as_slice() else {
        panic!("fixture endpoints")
    };
    async fn notes(
        driver: &dyn datazen_driver_api::DatabaseDriver,
        config: &ConnectionConfig,
        database: &str,
        schema: &str,
    ) -> Vec<Vec<Option<Value>>> {
        let mut config = config.clone();
        config.database = Some(database.into());
        config.schema = Some(schema.into());
        config.read_only = true;
        let handle = driver.connect(&config).await.unwrap();
        // Schema names are constants from this isolated fixture, not user input.
        let rows = driver
            .query(
                &handle,
                &format!("SELECT note FROM {schema}.records ORDER BY id"),
            )
            .await
            .unwrap()
            .rows;
        driver.disconnect(handle).await.unwrap();
        rows
    }
    let scopes = [
        (
            "datazen_sync_actual",
            "qa_source",
            vec!["same", "scoped-update", "scoped-insert"],
        ),
        (
            "datazen_sync_destination",
            "qa_selected_target",
            vec!["same", "old"],
        ),
        ("datazen_sync_default", "public", vec!["decoy-default"]),
        (
            "datazen_sync_default",
            "qa_target",
            vec!["decoy-target-default"],
        ),
        ("datazen_sync_actual", "public", vec!["decoy-actual-public"]),
        (
            "datazen_sync_destination",
            "public",
            vec!["decoy-destination-public"],
        ),
    ];
    for (database, schema, expected) in &scopes {
        assert_eq!(
            notes(driver.as_ref(), &configs[0], database, schema).await,
            expected
                .iter()
                .map(|note| vec![Some(Value::String((*note).into()))])
                .collect::<Vec<_>>()
        );
    }

    let ctx = crate::host_request_context();
    let jobs = super::super::super::apply::jobs_host(directory.path())
        .await
        .unwrap();
    let id = interrupted(
        &jobs,
        "pg-apply-interrupted",
        APPLY_KIND,
        super::super::super::apply::job_owner(ctx),
        selected_pair(source, destination),
        true,
    )
    .await;
    let mut absent_schema = destination.clone();
    absent_schema.sql_scope.as_mut().unwrap().schema = Some("no_such_recovery_schema".into());
    let absent = interrupted(
        &jobs,
        "pg-apply-missing-schema",
        APPLY_KIND,
        super::super::super::apply::job_owner(ctx),
        selected_pair(source, &absent_schema),
        true,
    )
    .await;
    drop(jobs);
    let jobs = super::super::super::apply::jobs_host(directory.path())
        .await
        .unwrap();
    let absent_before = jobs.details(ctx, absent.clone()).await.unwrap();
    assert_eq!(
        verify(
            &jobs,
            &service,
            &registry,
            absent.clone(),
            absent_before.state_version,
            source,
            &absent_schema
        )
        .await
        .unwrap_err(),
        SCOPE_MISMATCH
    );
    assert_eq!(jobs.details(ctx, absent).await.unwrap(), absent_before);
    let pending = jobs.details(ctx, id.clone()).await.unwrap();
    let mut same_profile_wrong_scope = destination.clone();
    same_profile_wrong_scope.sql_scope.as_mut().unwrap().schema = Some("public".into());
    assert_eq!(
        verify(
            &jobs,
            &service,
            &registry,
            id.clone(),
            pending.state_version,
            source,
            &same_profile_wrong_scope
        )
        .await
        .unwrap_err(),
        SCOPE_MISMATCH
    );
    let mut wrong_physical = destination.clone();
    wrong_physical.identity.clone_from(&source.identity);
    assert_eq!(
        verify(
            &jobs,
            &service,
            &registry,
            id.clone(),
            pending.state_version,
            source,
            &wrong_physical
        )
        .await
        .unwrap_err(),
        SCOPE_MISMATCH
    );
    assert_eq!(jobs.details(ctx, id.clone()).await.unwrap(), pending);
    assert_manual_review(&jobs, &service, &registry, &id, source, destination).await;
    for (database, schema, expected) in &scopes {
        assert_eq!(
            notes(driver.as_ref(), &configs[0], database, schema).await,
            expected
                .iter()
                .map(|note| vec![Some(Value::String((*note).into()))])
                .collect::<Vec<_>>()
        );
    }
}
