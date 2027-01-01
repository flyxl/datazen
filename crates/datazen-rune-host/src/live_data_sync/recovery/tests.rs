use super::*;

use crate::{live::host_registry, store::FileConnectionRepository};
use datazen::{
    execution::EffectOutcome,
    jobs::job::JobDefinition,
    migration::data_sync::job::body::{CHECKPOINT_VERSION, HANDLER_VERSION, PLAN_VERSION},
    shared::{
        context::OwnerRef,
        id::{IdempotencyKey, WorkerId},
    },
};
use datazen_driver_api::ConnectionConfig;
use datazen_ui_api::native_transfer::{NativeSqlScope, TransferChoice, TransferSide};

async fn interrupted(
    jobs: &JobHost,
    id: &str,
    kind: &str,
    owner: OwnerRef,
    targets: Vec<JobRecoveryTarget>,
    claimed: bool,
) -> JobId {
    let ctx = crate::host_request_context();
    let id = JobId::new(id);
    let mut payload = serde_json::json!({
        "planVersion": PLAN_VERSION,
        "handlerVersion": HANDLER_VERSION,
        "checkpointVersion": CHECKPOINT_VERSION,
        "recoveryTargets": targets,
        "recoveryPolicy": "verify-only",
    });
    if kind == APPLY_KIND {
        payload["consumedPlanId"] = format!("plan-{}", id.as_str()).into();
    }
    let definition = JobDefinition {
        job_id: id.clone(),
        organization_id: ctx.organization_id.clone(),
        kind: kind.into(),
        owner,
        payload,
        created_at: jobs.now(),
    };
    jobs.accept(ctx, definition, &IdempotencyKey::new(id.as_str()))
        .await
        .unwrap();
    if claimed {
        jobs.repository()
            .claim(ctx, id.clone(), WorkerId::new("interrupted-test-worker"))
            .await
            .unwrap();
    }
    id
}

fn selected_pair(
    source: &TransferEndpoint,
    target_ep: &TransferEndpoint,
) -> Vec<JobRecoveryTarget> {
    vec![target(source).unwrap().1, target(target_ep).unwrap().1]
}

async fn assert_manual_review(
    jobs: &JobHost,
    service: &ConnectionService,
    registry: &DriverRegistry,
    id: &JobId,
    source: &TransferEndpoint,
    destination: &TransferEndpoint,
) {
    let ctx = crate::host_request_context();
    let pending = jobs.details(ctx, id.clone()).await.unwrap();
    assert_eq!(pending.job.state, JobState::Failed);
    assert_eq!(
        pending.recovery.as_ref().unwrap().verdict,
        JobRecoveryVerdict::PendingVerification
    );
    let stale = JobStateVersion::new(pending.state_version.get() + 1);
    assert_eq!(
        verify(
            jobs,
            service,
            registry,
            id.clone(),
            stale,
            source,
            destination
        )
        .await
        .unwrap_err(),
        UNAVAILABLE
    );
    assert_eq!(jobs.details(ctx, id.clone()).await.unwrap(), pending);
    let verified = verify(
        jobs,
        service,
        registry,
        id.clone(),
        pending.state_version,
        source,
        destination,
    )
    .await
    .unwrap();
    assert_eq!(verified.job.state, JobState::Failed);
    assert_eq!(verified.job.effect_outcome, Some(EffectOutcome::Unknown));
    assert_eq!(
        verified.recovery.as_ref().unwrap().verdict,
        JobRecoveryVerdict::RequireManualReview
    );
    assert_eq!(
        verified.recovery.as_ref().unwrap().reason_code.as_deref(),
        Some("syncEffectsRequireFreshComparison")
    );
    assert_eq!(verified.recovery.as_ref().unwrap().resume_through, None);
    assert_eq!(verified.commit_boundaries, pending.commit_boundaries);
    assert_eq!(verified.domain_results, pending.domain_results);
    assert_eq!(verified.job.progress, pending.job.progress);
    assert_eq!(verified.recovery_targets, pending.recovery_targets);
    assert!(verified.state_version > pending.state_version);
    assert_eq!(
        verify(
            jobs,
            service,
            registry,
            id.clone(),
            verified.state_version,
            source,
            destination
        )
        .await
        .unwrap_err(),
        UNAVAILABLE
    );
    assert_eq!(jobs.details(ctx, id.clone()).await.unwrap(), verified);
}

#[test]
fn stable_target_retains_namespace_digest_and_never_stores_physical_identity() {
    let endpoint = TransferEndpoint {
        explicit_scope: true,
        connection_id: "selected-profile".into(),
        table: "records".into(),
        identity: "driver-opaque-server/database".into(),
        sql_scope: Some(NativeSqlScope {
            engine: "test".into(),
            database: "selected-db".into(),
            schema: Some("selected-schema".into()),
        }),
    };
    let scope = endpoint.sql_scope.as_ref().unwrap();
    let original = Sha256::digest(serde_json::to_vec(&(&scope.database, &scope.schema)).unwrap());
    let proof = target(&endpoint).unwrap();
    assert_eq!(proof.0, format!("scope:{original:x}"));
    assert_eq!(proof.1.object_ids[0], proof.0);
    let encoded = serde_json::to_string(&proof.1).unwrap();
    assert!(!encoded.contains(&endpoint.identity));
    assert!(!encoded.contains("selected-db"));
    assert!(!encoded.contains("selected-schema"));
    // Table selection is irrelevant to endpoint reauthorization as it is
    // in the React window. Scope, profile and physical identity are not.
    let mut changed = endpoint.clone();
    changed.table = "another-table".into();
    assert_eq!(target(&changed).unwrap(), proof);
    changed.identity = "another-physical-database".into();
    assert_eq!(target(&changed).unwrap().0, proof.0);
    assert_ne!(target(&changed).unwrap().1, proof.1);
    changed = endpoint.clone();
    changed.sql_scope.as_mut().unwrap().schema = Some("other-schema".into());
    assert_ne!(target(&changed).unwrap().0, proof.0);
    changed = endpoint.clone();
    changed.connection_id = "other-profile".into();
    assert_ne!(target(&changed).unwrap().1, proof.1);
}

#[tokio::test]
async fn restart_recovers_only_authorized_real_sqlite_scope_read_only_without_replay() {
    let directory = tempfile::tempdir().unwrap();
    let repo = Arc::new(
        FileConnectionRepository::open(&directory.path().join("connections.json")).unwrap(),
    );
    let service = ConnectionService::new(repo);
    let registry = host_registry();
    let driver = registry.get(&"sqlite".into()).await.unwrap();
    let mut endpoints = Vec::new();
    let mut configs = Vec::new();
    let mut files = Vec::new();
    for (id, marker) in [("source", 1), ("target", 2), ("decoy", 3)] {
        let path = directory.path().join(format!("{id}.sqlite"));
        std::fs::File::create(&path).unwrap();
        let mut config: ConnectionConfig = serde_json::from_value(serde_json::json!({
            "id": id, "name": id, "databaseType": "sqlite", "database": path,
        }))
        .unwrap();
        let handle = driver.connect(&config).await.unwrap();
        driver
            .execute(&handle, "CREATE TABLE records(id INT PRIMARY KEY)")
            .await
            .unwrap();
        driver
            .execute(&handle, &format!("INSERT INTO records VALUES ({marker})"))
            .await
            .unwrap();
        driver.disconnect(handle).await.unwrap();
        config.read_only = id == "source";
        service
            .save(&crate::host_connection_scope(), config.clone())
            .await
            .unwrap();
        let catalog = super::super::super::live_transfer::catalog(
            &service,
            &registry,
            TransferChoice {
                connection_id: id.into(),
                requested_scope: None,
                table: Some("records".into()),
            },
            false,
            TransferSide::Source,
            super::super::super::live_sql_transfer::TargetScope::Namespace,
        )
        .await
        .unwrap();
        endpoints.push(TransferEndpoint {
            connection_id: id.into(),
            table: "records".into(),
            explicit_scope: false,
            identity: catalog.identity,
            sql_scope: catalog.sql_scope,
        });
        configs.push(config);
        files.push((path.clone(), std::fs::read(path).unwrap()));
    }
    let [source, destination, decoy] = endpoints.as_slice() else {
        panic!("fixture endpoints")
    };
    let ctx = crate::host_request_context();
    let jobs = super::super::apply::jobs_host(directory.path())
        .await
        .unwrap();
    let owner = super::super::apply::job_owner(ctx);
    let targets = selected_pair(source, destination);
    let id = interrupted(
        &jobs,
        "sync-prepare-interrupted",
        PREPARE_KIND,
        owner.clone(),
        targets.clone(),
        true,
    )
    .await;
    let not_executed = interrupted(
        &jobs,
        "sync-queued",
        PREPARE_KIND,
        owner.clone(),
        targets.clone(),
        false,
    )
    .await;
    let legacy = interrupted(
        &jobs,
        "sync-legacy",
        PREPARE_KIND,
        owner.clone(),
        Vec::new(),
        true,
    )
    .await;
    let old_apply = interrupted(
        &jobs,
        "old-apply",
        APPLY_KIND,
        owner,
        targets
            .iter()
            .map(|target| JobRecoveryTarget {
                connection_id: target.connection_id.clone(),
                object_ids: vec![target.object_ids[0].clone()],
            })
            .collect(),
        true,
    )
    .await;
    let foreign = interrupted(
        &jobs,
        "sync-foreign",
        PREPARE_KIND,
        OwnerRef::ClientSession {
            client_instance_id: ctx.client_instance_id.clone(),
            purpose: "different-purpose".into(),
        },
        targets,
        true,
    )
    .await;
    drop(jobs);
    // Reopen the durable real local job store: startup marks interrupted
    // running jobs pending, and never dispatches a plan.
    let jobs = super::super::apply::jobs_host(directory.path())
        .await
        .unwrap();
    for (id, error) in [
        (&not_executed, UNAVAILABLE),
        (&foreign, UNAVAILABLE),
        (&legacy, LEGACY_SCOPE),
        (&old_apply, LEGACY_SCOPE),
    ] {
        let before = jobs.details(ctx, id.clone()).await.unwrap();
        assert_eq!(
            verify(
                &jobs,
                &service,
                &registry,
                id.clone(),
                before.state_version,
                source,
                destination
            )
            .await
            .unwrap_err(),
            error
        );
        assert_eq!(jobs.details(ctx, id.clone()).await.unwrap(), before);
    }
    let pending = jobs.details(ctx, id.clone()).await.unwrap();
    assert_eq!(
        verify(
            &jobs,
            &service,
            &registry,
            id.clone(),
            pending.state_version,
            source,
            decoy
        )
        .await
        .unwrap_err(),
        SCOPE_MISMATCH
    );
    assert_eq!(
        verify(
            &jobs,
            &service,
            &registry,
            id.clone(),
            pending.state_version,
            destination,
            source
        )
        .await
        .unwrap_err(),
        SCOPE_MISMATCH
    );
    // Change exactly the saved target ID to the decoy database while keeping
    // the old UI receipt. Fresh driver identity must reject it.
    let mut changed = configs[1].clone();
    changed.database.clone_from(&configs[2].database);
    service
        .save(&crate::host_connection_scope(), changed)
        .await
        .unwrap();
    assert!(verify(
        &jobs,
        &service,
        &registry,
        id.clone(),
        pending.state_version,
        source,
        destination
    )
    .await
    .unwrap_err()
    .contains("identity changed"));
    service
        .save(&crate::host_connection_scope(), configs[1].clone())
        .await
        .unwrap();
    assert_eq!(jobs.details(ctx, id.clone()).await.unwrap(), pending);
    assert_manual_review(&jobs, &service, &registry, &id, source, destination).await;
    let verified = jobs.details(ctx, id.clone()).await.unwrap();
    drop(jobs);
    let reopened = super::super::apply::jobs_host(directory.path())
        .await
        .unwrap();
    assert_eq!(reopened.details(ctx, id).await.unwrap(), verified);
    for (path, bytes) in files {
        assert_eq!(
            std::fs::read(path).unwrap(),
            bytes,
            "read-only verification must not modify any fixture database"
        );
    }
}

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
        let catalog = super::super::compare::catalog(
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
    let jobs = super::super::apply::jobs_host(directory.path())
        .await
        .unwrap();
    let id = interrupted(
        &jobs,
        "pg-apply-interrupted",
        APPLY_KIND,
        super::super::apply::job_owner(ctx),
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
        super::super::apply::job_owner(ctx),
        selected_pair(source, &absent_schema),
        true,
    )
    .await;
    drop(jobs);
    let jobs = super::super::apply::jobs_host(directory.path())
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
