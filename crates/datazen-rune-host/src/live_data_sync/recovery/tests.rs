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
use datazen_ui_api::{
    native_data_sync::{Request, Response, TablePair},
    native_transfer::{NativeSqlScope, TransferChoice, TransferSide},
    ports::TransferPort,
    AdapterDelivery, AdapterJob, DesktopAdapter,
};

async fn verify(
    jobs: &JobHost,
    service: &ConnectionService,
    registry: &DriverRegistry,
    id: JobId,
    version: JobStateVersion,
    source: &TransferEndpoint,
    destination: &TransferEndpoint,
) -> Result<JobDetails, String> {
    super::verify(
        jobs,
        service,
        registry,
        id,
        version,
        &RecoveryEndpoint::from(source),
        &RecoveryEndpoint::from(destination),
    )
    .await
}

fn worker_response(port: &mut dyn DesktopAdapter) -> AdapterDelivery {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        for reply in port.poll_jobs() {
            if !matches!(reply, AdapterDelivery::NativeDataSyncJobProgress { .. }) {
                return reply;
            }
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the detached recovery port did not return"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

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
    let service = ConnectionService::new(repo.clone());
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
    let ui_id = interrupted(
        &jobs,
        "zz-recovery-through-native-port",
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
    let ui_pending = reopened.details(ctx, ui_id.clone()).await.unwrap();
    drop(reopened);
    // The actual detached Native worker hydrates the typed recovery receipt
    // and verifies it through its capability-bound Request/Response route.
    // LiveAdapter owns its own Tokio Runtime, just as at Native startup.
    // Create, poll and destroy it on the synchronous blocking worker, never
    // while an unrelated #[tokio::test] runtime is being polled (including
    // assertion unwinding). This keeps the genuine detached port lifecycle.
    let data_dir = directory.path().to_path_buf();
    let port_source = (*source).clone();
    let port_target = (*destination).clone();
    let port_job_id = ui_id.clone();
    let pending_version = ui_pending.state_version;
    let receipt = tokio::task::spawn_blocking(move || {
        let adapter = crate::live::LiveAdapter::with_data_dir(repo, &data_dir);
        let mut sync = adapter.open_native_sync_window_port().unwrap();
        let mut schema = adapter.open_native_schema_window_port().unwrap();
        assert!(sync.begin_job(AdapterJob::ReadNativeDataSyncJobs));
        let AdapterDelivery::NativeDataSyncJobsRead(Ok(receipts)) = worker_response(sync.as_mut())
        else {
            panic!("expected actual durable job history");
        };
        let receipt = receipts
            .iter()
            .find(|rec| rec.id == port_job_id.as_str())
            .unwrap();
        use datazen_ui_api::native_data_sync::{JobRecoveryVerdict as UiVerdict, RecoveryEvidence};
        assert_eq!(receipt.state_version, Some(pending_version.get()));
        assert_eq!(
            receipt.recovery_verdict,
            Some(UiVerdict::PendingVerification)
        );
        assert_eq!(receipt.recovery_evidence, None);

        // A real read-only comparison creates a plan before the recovery request.
        assert!(sync.begin_job(AdapterJob::NativeDataSync {
            epoch: 31,
            request: Request::Compare {
                source: port_source.clone(),
                target: port_target.clone(),
                tables: vec![TablePair {
                    source_table: "records".into(),
                    target_table: "records".into()
                }],
                scopes: Default::default(),
                options: Default::default(),
            }
        }));
        let AdapterDelivery::NativeDataSync {
            epoch: 31,
            result: Ok(Response::Compared(plan)),
        } = worker_response(sync.as_mut())
        else {
            panic!("expected a genuine SQLite comparison");
        };
        assert!(!plan.default_rows.is_empty());
        let verify_request = Request::VerifyRecovery {
            job_id: receipt.id.clone(),
            state_version: receipt.state_version.unwrap(),
            source: RecoveryEndpoint::from(&port_source),
            target: RecoveryEndpoint::from(&port_target),
        };
        assert!(!schema.begin_job(AdapterJob::NativeDataSync {
            epoch: 32,
            request: verify_request.clone()
        }));
        assert!(sync.begin_job(AdapterJob::NativeDataSync {
            epoch: 32,
            request: verify_request
        }));
        let AdapterDelivery::NativeDataSync {
            epoch: 32,
            result: Ok(Response::RecoveryVerified(receipt)),
        } = worker_response(sync.as_mut())
        else {
            panic!("expected verified typed recovery receipt");
        };
        assert_eq!(receipt.id, port_job_id.as_str());
        assert_eq!(
            receipt.recovery_verdict,
            Some(UiVerdict::RequireManualReview)
        );
        assert_eq!(
            receipt.recovery_evidence,
            Some(RecoveryEvidence::ScopeReauthorized)
        );
        assert!(receipt.state_version.unwrap() > pending_version.get());
        // Recovery cannot resurrect a review minted before acknowledgement.
        assert!(sync.begin_job(AdapterJob::NativeDataSync {
            epoch: 33,
            request: Request::Preview {
                plan: plan.plan,
                rows: plan.default_rows,
            }
        }));
        let AdapterDelivery::NativeDataSync {
            epoch: 33,
            result: Err(message),
        } = worker_response(sync.as_mut())
        else {
            panic!("old plan must be refused");
        };
        assert!(message.contains("expired"));
        drop(sync);
        drop(schema);
        drop(adapter);
        receipt
    })
    .await
    .unwrap();
    let reopened = super::super::apply::jobs_host(directory.path())
        .await
        .unwrap();
    let verified = reopened.details(ctx, ui_id).await.unwrap();
    assert_eq!(
        verified.recovery.as_ref().unwrap().verdict,
        JobRecoveryVerdict::RequireManualReview
    );
    assert_eq!(Some(verified.state_version.get()), receipt.state_version);
    let mut unavailable = verified.clone();
    unavailable.recovery.as_mut().unwrap().reason_code = Some("verificationUnavailable".into());
    assert_eq!(
        super::super::apply::terminal_receipt(&unavailable)
            .unwrap()
            .recovery_evidence,
        Some(RecoveryEvidence::Unavailable)
    );
    let records = reopened
        .list(
            ctx,
            datazen::jobs::job::JobFilter {
                organization_id: ctx.organization_id.clone(),
                states: Vec::new(),
                owner: Some(super::super::apply::job_owner(ctx)),
                after: None,
                limit: None,
            },
        )
        .await
        .unwrap();
    let prepared = records
        .iter()
        .find(|record| {
            record.view.kind == PREPARE_KIND
                && record.view.job_id.as_str().starts_with("sync-prepare-")
                && record.view.job_id.as_str() != "sync-prepare-interrupted"
        })
        .unwrap();
    let prepared = reopened
        .details(ctx, prepared.view.job_id.clone())
        .await
        .unwrap();
    assert_eq!(
        prepared.recovery_targets,
        selected_pair(source, destination)
    );
    assert_eq!(prepared.recovery_policy.as_deref(), Some("verify-only"));
    for (path, bytes) in files {
        assert_eq!(
            std::fs::read(path).unwrap(),
            bytes,
            "read-only verification must not modify any fixture database"
        );
    }
}

#[path = "tests/postgres.rs"]
mod postgres;
