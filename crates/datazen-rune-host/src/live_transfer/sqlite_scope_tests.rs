use super::*;
use crate::store::{test_support::sqlite_config, FileConnectionRepository};
use datazen_driver_api::Value;
use datazen_ui_api::{
    native_transfer_scope::{Bound, Condition, Predicate, Recordset, SourceSelection},
    FilterConnector, FilterOperator,
};
use std::sync::Arc;

#[test]
fn sqlite_filters_and_range_are_bound_to_read_only_review() {
    let temporary = tempfile::tempdir().unwrap();
    let source_path = temporary.path().join("source.sqlite");
    let target_path = temporary.path().join("target.sqlite");
    std::fs::File::create(&source_path).unwrap();
    std::fs::File::create(&target_path).unwrap();
    let source = sqlite_config("source", Some(source_path.to_str().unwrap().into()));
    let target = sqlite_config("target", Some(target_path.to_str().unwrap().into()));
    let service = ConnectionService::new(Arc::new(
        FileConnectionRepository::open(&temporary.path().join("connections.json")).unwrap(),
    ));
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();

    runtime.block_on(async {
        let registry = crate::live::host_registry();
        let driver = driver(&registry).await.unwrap();
        let scope = crate::host_connection_scope();
        for config in [&source, &target] {
            let handle = driver.connect(config).await.unwrap();
            driver
                .execute(&handle, "CREATE TABLE fixture (id INTEGER PRIMARY KEY, note TEXT)")
                .await
                .unwrap();
            if config.id == source.id {
                driver
                    .execute(
                        &handle,
                        "INSERT INTO fixture VALUES (1, 'O''Brien'), (2, 'ignore'), (3, 'O''Brien'), (4, 'O''Brien')",
                    )
                    .await
                    .unwrap();
            }
            driver.disconnect(handle).await.unwrap();
            let mut saved = config.clone();
            saved.read_only = config.id == source.id;
            service.save(&scope, saved).await.unwrap();
        }

        let mut endpoints = Vec::new();
        for config in [&source, &target] {
            let scope = catalog(
                &service,
                &registry,
                TransferChoice { requested_scope: None, connection_id: config.id.clone(), table: Some("fixture".into()) },
                false,
                TransferSide::Source,
                crate::live::live_sql_transfer::TargetScope::Fixed,
            ).await.unwrap();
            assert_eq!(scope.primary_keys, ["id"]);
            endpoints.push(TransferEndpoint {
                explicit_scope: false,
                connection_id: scope.choice.connection_id,
                table: scope.choice.table.unwrap(),
                identity: scope.identity,
                sql_scope: scope.sql_scope,
            });
        }
        let request = NativeTransferRequest {
            source: endpoints[0].clone(),
            target: endpoints[1].clone(),
            columns: vec![("id".into(), "id".into()), ("note".into(), "note".into())],
            options: Default::default(),
            source_selection: SourceSelection {
                predicate: Some(Predicate {
                    logic: FilterConnector::And,
                    filters: vec![Condition {
                        column: "note".into(),
                        operator: FilterOperator::Eq,
                        value: serde_json::json!("O'Brien"),
                    }],
                }),
                recordset: Some(Recordset {
                    order_by: Some("id".into()),
                    start: Some(Bound { value: serde_json::json!(2), inclusive: true }),
                    limit: Some(1),
                    ..Default::default()
                }),
            },
            reviewed_schema: None,
        };
        let before = [std::fs::read(&source_path).unwrap(), std::fs::read(&target_path).unwrap()];
        let mut observation = TransferObservation::default();
        assert!(run_observed(&service, &registry, request.clone(), &mut observation).await.is_err());
        let preview = review(&service, &registry, request.clone()).await.unwrap();
        assert_eq!(preview.source_selection.estimated_rows, Some(1));
        assert!(preview.source_selection.predicate.as_deref().is_some_and(|predicate| !predicate.contains("Brien")));
        let mut approved = request;
        approved.reviewed_schema = Some(preview.fingerprint);
        let mut altered = approved.clone();
        altered.source_selection.recordset.as_mut().unwrap().limit = Some(2);
        assert!(run_observed(&service, &registry, altered, &mut observation).await.is_err());
        let mut stale = approved.clone();
        stale.target.identity.push_str("-different");
        let error = run_observed(&service, &registry, stale, &mut observation).await.unwrap_err();
        assert!(error.contains("file changed"));
        assert!(!observation.write_observer().load(std::sync::atomic::Ordering::SeqCst));
        assert_eq!([std::fs::read(&source_path).unwrap(), std::fs::read(&target_path).unwrap()], before);
        assert_eq!(run_observed(&service, &registry, approved, &mut observation).await, Ok(1));
        let handle = driver.connect(&target).await.unwrap();
        let rows = driver.query(&handle, "SELECT id, note FROM fixture").await.unwrap().rows;
        assert_eq!(rows, vec![vec![Some(Value::Integer(3)), Some(Value::String("O'Brien".into()))]]);
        driver.disconnect(handle).await.unwrap();
        assert_eq!(std::fs::read(&source_path).unwrap(), before[0]);
    });
}
