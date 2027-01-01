use super::*;
use crate::execution::runtime::driver_acquisition::{acquire_described_resource, BudgetMode};
use datazen_driver_api::{namespace::NamespaceTarget, DatabaseDriver, Value};
use std::sync::{
    atomic::{AtomicU32, Ordering},
    Arc, Mutex,
};

#[test]
fn terminal_keeps_driver_state_effect_and_precedence() {
    use ds::{CompletionStatus as Status, EffectOutcome as Effect};
    let completed_transaction =
        ds::TransactionObservation::finished(ds::TransactionState::Idle, Effect::Completed, 7);
    for (fallback, expected_state) in [
        (Effect::Unknown, rc::ExecutionState::Failed),
        (Effect::NotStarted, rc::ExecutionState::Succeeded),
        (Effect::Completed, rc::ExecutionState::Succeeded),
    ] {
        assert_eq!(
            terminal(None, None, fallback),
            (expected_state, map::effect(fallback))
        );
        assert_eq!(
            terminal(None, Some(&completed_transaction), fallback),
            (rc::ExecutionState::Succeeded, rc::EffectOutcome::Completed),
        );
        let mut completion = ds::ExecutionCompletion::not_started();
        for (status, expected) in [
            (Status::Succeeded, rc::ExecutionState::Succeeded),
            (
                Status::Failed {
                    code: ds::ExecutionErrorCode::HostRejected,
                },
                rc::ExecutionState::Failed,
            ),
            (
                Status::Cancelled {
                    code: ds::ExecutionErrorCode::HostRejected,
                },
                rc::ExecutionState::Cancelled,
            ),
        ] {
            completion.completion_status = status;
            for effect in [
                Effect::Completed,
                Effect::RolledBack,
                Effect::PartiallyApplied,
                Effect::Unknown,
                Effect::NotStarted,
            ] {
                completion.effect_outcome = effect;
                assert_eq!(
                    terminal(Some(&completion), Some(&completed_transaction), fallback),
                    (expected, map::effect(effect))
                );
            }
        }
    }
}

#[tokio::test]
async fn context_revision_only_advances_when_observation_changes() {
    let observed = map::context(&ds::SessionContext::unobserved());
    let previous = tokio::sync::Mutex::new(observed.clone());
    let revision = tokio::sync::Mutex::new(0);
    assert_eq!(
        advance_context_revision(&revision, &previous, 12, &observed)
            .await
            .unwrap(),
        12
    );
    assert_eq!(
        advance_context_revision(&revision, &previous, 9, &observed)
            .await
            .unwrap(),
        12
    );
    let mut changed = observed.clone();
    changed.namespace.database = "actual database".into();
    assert_eq!(
        advance_context_revision(&revision, &previous, 9, &changed)
            .await
            .unwrap(),
        13
    );
    assert_eq!(*previous.lock().await, changed);
    assert!(matches!(
        advance_context_revision(&revision, &previous, u64::MAX, &observed).await,
        Err(rc::ProviderError::ProtocolError(ref reason)) if reason == "context revision exhausted"
    ));
    assert_eq!(
        *previous.lock().await,
        changed,
        "overflow cannot replace the observation"
    );
    assert_eq!(*revision.lock().await, u64::MAX);
}

#[test]
fn cancel_receipt_never_invents_missing_state_or_accepts_unregistered() {
    use ds::{CancelDisposition as D, ExecutionState as S};
    use rc::port::CancelDisposition as R;
    let receipt = |disposition, state| ds::CancelReceipt {
        execution_id: QueryExecutionId::new("fixture"),
        disposition,
        state,
    };
    for (d, s, expected) in [
        (D::Requested, S::CancelRequested, R::Requested),
        (D::AlreadyFinished, S::Succeeded, R::AlreadyFinished),
        (D::Unsupported, S::Running, R::Unsupported),
    ] {
        assert_eq!(
            cancel_receipt(receipt(d, Some(s))).unwrap(),
            ResourceCancel {
                disposition: expected,
                state: map::state(s),
            }
        );
        assert!(matches!(
            cancel_receipt(receipt(d, None)),
            Err(rc::ProviderError::ProtocolError(_))
        ));
    }
    assert!(matches!(
        cancel_receipt(receipt(D::NotRegistered, Some(S::Running))),
        Err(rc::ProviderError::HostRejected(ref reason)) if reason == "cancel target not registered"
    ));
}

#[test]
fn finalize_only_accepts_exact_resource_epoch_and_registered_transactions() {
    let mut request = FinalizeHandles {
        resource_id: "fixture".into(),
        handles: vec![rc::SessionHandleRef {
            handle_id: rc::HandleId::new("transaction"),
            resource_id: rc::ResourceId::new("fixture"),
            runtime_epoch: rc::Counter::new(8),
            kind: rc::HandleKind::Transaction,
            closed: false,
        }],
        disposition: HandleDisposition::Rollback,
    };
    assert_eq!(active_transaction_handles(&request, 8).unwrap(), 1);
    assert!(matches!(
        active_transaction_handles(&request, 9),
        Err(rc::ProviderError::HostRejected(_))
    ));
    request.handles[0].kind = rc::HandleKind::Cursor;
    assert_eq!(
        active_transaction_handles(&request, 8),
        Err(rc::ProviderError::CapabilityUnsupported)
    );
    let mut foreign = request.handles[0].clone();
    foreign.handle_id = rc::HandleId::new("other");
    foreign.resource_id = rc::ResourceId::new("another fixture");
    request.handles.push(foreign);
    assert!(
        matches!(
            active_transaction_handles(&request, 8),
            Err(rc::ProviderError::HostRejected(_))
        ),
        "foreign binding takes precedence over the earlier unsupported handle"
    );
    request.handles.pop();
    request.handles[0].closed = true;
    assert_eq!(active_transaction_handles(&request, 8).unwrap(), 0);
    request.handles[0].resource_id = rc::ResourceId::new("another fixture");
    assert!(matches!(
        active_transaction_handles(&request, 8),
        Err(rc::ProviderError::HostRejected(_))
    ));
}

#[derive(Default)]
struct Budget(AtomicU32);

#[async_trait::async_trait]
impl dr::BudgetPort for Budget {
    async fn acquire_physical_connections(
        &self,
        requested: u32,
    ) -> Result<dr::BudgetPermit, dr::ResourceError> {
        assert_eq!(requested, 1);
        assert_eq!(self.0.fetch_add(requested, Ordering::SeqCst), 0);
        Ok(dr::BudgetPermit {
            permit_id: "dispatch-fixture".into(),
            physical_connections: requested,
        })
    }

    async fn release_physical_connections(
        &self,
        permit: &dr::BudgetPermit,
    ) -> Result<(), dr::ResourceError> {
        assert_eq!(permit.permit_id, "dispatch-fixture");
        assert_eq!(
            self.0
                .fetch_sub(permit.physical_connections, Ordering::SeqCst),
            1
        );
        Ok(())
    }
}

#[derive(Default)]
struct Sink(Mutex<Vec<dr::ResultChunk>>);

#[async_trait::async_trait]
impl dr::ResultSink for Sink {
    async fn write(&self, chunk: dr::ResultChunk) -> Result<(), dr::ResourceError> {
        self.0.lock().unwrap().push(chunk);
        Ok(())
    }
    async fn complete(&self) -> Result<(), dr::ResourceError> {
        Ok(())
    }
    async fn fail(&self, _: &str) -> Result<(), dr::ResourceError> {
        Ok(())
    }
}

#[tokio::test]
async fn real_sqlite_dispatch_preserves_transaction_receipts_and_precise_reads() {
    let fixture = tempfile::tempdir().unwrap();
    let path = fixture.path().join("dispatch.sqlite");
    std::fs::File::create(&path).unwrap();
    let config: datazen_driver_api::ConnectionConfig = serde_json::from_value(serde_json::json!({
        "id": "driver-dispatch-actual",
        "name": "driver dispatch fixture",
        "databaseType": "sqlite",
        "database": path,
    }))
    .unwrap();
    let provider = datazen_driver_sqlite::factory()
        .resource_provider()
        .unwrap();
    let budget = Arc::new(Budget::default());
    let budget_port: Arc<dyn dr::BudgetPort> = budget.clone();
    let handle = acquire_described_resource(
        provider.as_ref(),
        &budget_port,
        dr::DescribeResourceRequest {
            connection_config: config.clone(),
            identity_scope: dr::IdentityScope::default(),
            target: NamespaceTarget::empty().with_database("main"),
            purpose: dr::ResourcePurpose::InteractiveQuery,
        },
        BudgetMode::Strict,
    )
    .await
    .unwrap();
    assert_eq!(budget.0.load(Ordering::SeqCst), 1);
    let sink = Sink::default();
    let call = |command: &'static str, input| {
        let provider = &provider;
        let handle = &handle;
        let sink = &sink;
        async move {
            let id = QueryExecutionId::new(uuid::Uuid::new_v4().to_string());
            execute(
                provider.as_ref(),
                handle,
                &id,
                dr::CommandCall::new(command, input),
                sink,
            )
            .await
        }
    };
    // Invalid platform options are a pre-wire refusal, not a driver result.
    assert!(matches!(
        execute(provider.as_ref(), &handle, &QueryExecutionId::new("invalid"),
            dr::CommandCall::new("platform.beginTransaction", serde_json::json!({"defersCommit": "invalid"})), &sink).await,
        Err(rc::ProviderError::HostRejected(ref reason)) if reason == "invalid transaction options"
    ));
    assert_ne!(
        provider
            .observe_session(&handle)
            .await
            .unwrap()
            .transaction
            .state,
        ds::TransactionState::Active
    );
    let created = call(
        "execute",
        serde_json::json!({"sql": "CREATE TABLE fixture (id INTEGER PRIMARY KEY, note TEXT)"}),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(created.0.is_some());
    assert!(created.1.is_none());

    for (id, operation, effect) in [
        (
            1,
            "platform.rollbackTransaction",
            ds::EffectOutcome::RolledBack,
        ),
        (
            9007199254740993_i64,
            "platform.commitTransaction",
            ds::EffectOutcome::Completed,
        ),
    ] {
        let (completion, transaction) = call(
            "platform.beginTransaction",
            serde_json::json!({"defersCommit":false}),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(completion.is_none());
        assert_eq!(transaction.unwrap().state, ds::TransactionState::Active);
        let (completion, transaction) = call(
            "execute",
            serde_json::json!({"sql": format!("INSERT INTO fixture VALUES ({id}, 'actual')")}),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(completion.is_some());
        assert!(transaction.is_none());
        let (completion, transaction) = call(operation, serde_json::json!({}))
            .await
            .unwrap()
            .unwrap();
        assert!(completion.is_none());
        let transaction = transaction.unwrap();
        assert_eq!(transaction.state, ds::TransactionState::Idle);
        assert_eq!(transaction.effect, Some(effect));
    }
    let (_, opened) = call(
        "platform.beginTransaction",
        serde_json::json!({"defersCommit":false}),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(opened.unwrap().state, ds::TransactionState::Active);
    let (completion, _) = call(
        "execute",
        serde_json::json!({"sql": "INSERT INTO fixture VALUES (2, 'finalize rollback')"}),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(completion.is_some());
    let finalization =
        finalize_transaction(provider.as_ref(), &handle, HandleDisposition::Rollback)
            .await
            .unwrap();
    assert_eq!(finalization.state, ds::TransactionState::Idle);
    assert_eq!(finalization.effect, Some(ds::EffectOutcome::RolledBack));
    let (completion, transaction) =
        call("query", serde_json::json!({"sql":"SELECT id FROM fixture"}))
            .await
            .unwrap()
            .unwrap();
    assert!(transaction.is_none());
    assert_eq!(
        terminal(completion.as_ref(), None, ds::EffectOutcome::Unknown).0,
        rc::ExecutionState::Succeeded
    );
    assert_eq!(
        sink.0.lock().unwrap().last().unwrap().rows,
        vec![vec![Some(Value::Integer(9007199254740993))]]
    );
    // SQLite explicitly has no precise cancellation state. Keep the same
    // fail-closed receipt error; do not synthesize or issue a session-wide kill.
    assert!(matches!(
        cancel(
            provider.as_ref(),
            &handle,
            &rc::ExecutionId::new("unregistered")
        )
        .await,
        Err(rc::ProviderError::ProtocolError(_))
    ));
    assert_eq!(
        provider.close_resource(&handle).await.unwrap(),
        ds::CloseDisposition::Closed
    );
    assert_eq!(budget.0.load(Ordering::SeqCst), 0);
    // A separate actual driver connection verifies the durable committed row
    // and the rolled-back row's absence after the original resource is closed.
    let independent = datazen_driver_sqlite::SqliteDriver::new();
    let independent_handle = independent.connect(&config).await.unwrap();
    assert_eq!(
        independent
            .query(&independent_handle, "SELECT id FROM fixture")
            .await
            .unwrap()
            .rows,
        vec![vec![Some(Value::Integer(9007199254740993))]]
    );
    independent.disconnect(independent_handle).await.unwrap();
}
