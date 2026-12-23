//! Resource-reclamation facts the Host is responsible for.
//!
//! These run on the in-memory fixture, so they observe the Host's lease and
//! budget accounting rather than a database server's own connection count.
//!
//! B2 connection 刀之后命令层没有 `_impl` 转发层：`release_connection` /
//! `save_connection` 走真实 `#[tauri::command]` 入口（经
//! `connection_command_test_host` 托管的 mock app）；仍存在的
//! `execute_driver_command_impl`（driver_command 域、后续刀）经托管态的
//! deref 继续可用。

use crate::commands::connection::connection_command_test_host::host_command_app;
use crate::commands::driver_command::{execute_driver_command_impl, ExecuteDriverCommandRequest};
use crate::testing::app_state_test_support::{rich_mock_options, TestAppState};
use datazen::application::sessions::ConnectionUseCases;
use datazen::execution::application::idempotency::IdempotentOperation;
use datazen::execution::application::requests::{
    CommandCall, ExecuteInSessionRequest, OpenSessionRequest,
};
use datazen::execution::target::{ExecutionTarget, NamespaceTarget};
use datazen::execution::{ExecutionState, SessionHandle};
use datazen::shared::context::OwnerRef;
use datazen::shared::id::ConnectionId;

fn query(session: &str) -> ExecuteDriverCommandRequest {
    ExecuteDriverCommandRequest {
        db_session_id: Some(session.to_owned()),
        driver_type: None,
        command: "query".into(),
        input: serde_json::json!({ "sql": "SELECT 1" }),
        database: None,
        schema: None,
    }
}

/// One session = one physical resource. Repeated statements on the live
/// session must not accumulate resources; releasing the session returns it.
#[tokio::test]
async fn repeated_statements_do_not_accumulate_physical_resources() {
    let test = TestAppState::with_resource_provider(rich_mock_options()).await;
    let (_config, session) = test.save_and_connect("resource-flat").await;

    let adapter = test
        .state
        .platform_require()
        .expect("platform ready")
        .clone();
    let runtime = adapter.runtime().expect("runtime ready");
    let before = runtime
        .observability_snapshot()
        .await
        .expect("observability snapshot");
    assert_eq!(before.physical_total, 1, "one resource for one session");
    assert_eq!(before.budget_in_use, 1, "one physical permit in use");
    assert_eq!(
        before.physical_limit, 16,
        "desktop budget limit is unchanged"
    );
    let connects = test.mock.connect_calls();

    let app = host_command_app(test);
    for _ in 0..32 {
        execute_driver_command_impl(&app.state(), query(&session))
            .await
            .expect("statement succeeds on the live session");
    }

    let after = runtime
        .observability_snapshot()
        .await
        .expect("observability snapshot");
    assert_eq!(
        after.physical_total, before.physical_total,
        "no new resource"
    );
    assert_eq!(after.budget_in_use, before.budget_in_use, "no new permit");
    assert_eq!(after.physical_limit, before.physical_limit);
    assert_eq!(
        app.keep.mock.connect_calls(),
        connects,
        "no extra driver connection was opened"
    );

    crate::commands::release_connection(app.state(), session)
        .await
        .expect("release succeeds");
    let closed = runtime
        .observability_snapshot()
        .await
        .expect("observability snapshot");
    assert_eq!(closed.physical_total, 0, "release returns the resource");
    assert_eq!(closed.budget_in_use, 0, "release returns the permit");
}

/// Saving a profile bumps its revision. Sessions opened on the old revision are
/// unusable from then on, so the save must also return their quota instead of
/// leaving orphan sessions that pin physical connections until tab close.
#[tokio::test]
async fn saving_a_profile_retires_its_sessions_and_reconnect_succeeds() {
    let test = TestAppState::with_resource_provider(rich_mock_options()).await;
    test.save_connection("profile-retire").await;
    let first = test.open_runtime_session("profile-retire").await;
    let second = test.open_runtime_session("profile-retire").await;

    let adapter = test
        .state
        .platform_require()
        .expect("platform ready")
        .clone();
    let runtime = adapter.runtime().expect("runtime ready");
    let before = runtime
        .observability_snapshot()
        .await
        .expect("observability snapshot");
    assert_eq!(before.physical_total, 2);
    assert_eq!(before.budget_in_use, 2);
    assert_eq!(runtime.registered_session_ids().len(), 2);

    let mut config = test
        .store
        .get_connection("profile-retire")
        .await
        .expect("profile exists");
    config.name = "Renamed profile".into();

    let app = host_command_app(test);
    // None 与旧 `save_connection_impl(..., false)` 同语义：命令体
    // `clear_missing_credentials.unwrap_or(false)`。
    crate::commands::save_connection(app.state(), config, None)
        .await
        .expect("save succeeds");

    assert!(
        runtime.registered_session_ids().is_empty(),
        "saving a profile closes every session on it"
    );
    let after = runtime
        .observability_snapshot()
        .await
        .expect("observability snapshot");
    assert_eq!(after.physical_total, 0, "physical resources returned");
    assert_eq!(after.budget_in_use, 0, "budget permits returned");
    for old in [&first, &second] {
        let error = execute_driver_command_impl(&app.state(), query(old))
            .await
            .expect_err("a retired session is not reusable");
        assert!(
            matches!(error, crate::commands::CommandError::NotFound(_)),
            "retired session must be reported as gone, got {error:?}"
        );
    }

    let reconnected = crate::commands::connect(app.state(), "profile-retire".into())
        .await
        .expect("reconnect succeeds")
        .db_session_id;
    let reopened = runtime
        .observability_snapshot()
        .await
        .expect("observability snapshot");
    assert_eq!(reopened.physical_total, 1, "reconnect opens one resource");
    assert_eq!(reopened.budget_in_use, 1);
    execute_driver_command_impl(&app.state(), query(&reconnected))
        .await
        .expect("reconnected session executes");
}

/// Query editor execution may target a namespace without changing the
/// retained session context. History must be attributed to that request's
/// target so database-scoped cleanup preserves entries from peer databases.
#[tokio::test]
async fn runtime_query_history_uses_per_request_database_target() {
    let test = TestAppState::with_resource_provider(rich_mock_options()).await;
    let connection_id = "history-target";
    let config = test.save_connection(connection_id).await;
    let original_database = config.database.as_deref().unwrap_or("app");
    let adapter = test
        .state
        .platform_require()
        .expect("platform is ready")
        .clone();
    let context = adapter.begin_call().context().clone();
    let runtime = adapter.runtime().expect("runtime is ready");
    let open_token = runtime
        .issue_submission_token(&context, IdempotentOperation::OpenSession, None)
        .await
        .expect("session token issues");
    let opened = runtime
        .open_session(
            &context,
            OpenSessionRequest::new(
                ExecutionTarget::new(
                    ConnectionId::new(connection_id),
                    NamespaceTarget::database(original_database),
                ),
                OwnerRef::ClientSession {
                    client_instance_id: context.client_instance_id.clone(),
                    purpose: "queryHistoryTargetTest".into(),
                },
                open_token.idempotency_key,
            ),
        )
        .await
        .expect("runtime session opens");
    let handle: SessionHandle = opened.session.handle;
    let execution_token = runtime
        .issue_submission_token(
            &context,
            IdempotentOperation::ExecuteInSession,
            Some(&handle),
        )
        .await
        .expect("execution token issues");
    let receipt = runtime
        .execute_in_session(
            &context,
            ExecuteInSessionRequest::new(
                handle.clone(),
                CommandCall::new(
                    "query",
                    serde_json::json!({
                        "sql": "SELECT 1 AS request_database_target",
                        "recordHistory": true,
                        "database": "analytics",
                    }),
                ),
                execution_token.idempotency_key,
            ),
        )
        .await
        .expect("targeted query is admitted");
    let view = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            let view = runtime
                .get_execution(&context, receipt.execution_id.clone())
                .await
                .expect("execution remains readable");
            if view.state.is_terminal() {
                break view;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("query execution reaches a terminal state");
    assert_eq!(view.state, ExecutionState::Succeeded);
    let session_after = runtime
        .get_session(&context, handle)
        .await
        .expect("session remains available");
    assert_eq!(
        session_after.observed_context.namespace.database.as_deref(),
        Some(original_database),
        "per-request database target must not silently change session context"
    );

    let history = adapter
        .require_history_service()
        .expect("history service is ready")
        .recent_query_history(10, Some(connection_id), None, None)
        .await;
    let entry = history
        .iter()
        .find(|entry| entry.sql == "SELECT 1 AS request_database_target")
        .expect("targeted query was recorded");
    assert_eq!(entry.database, "analytics");
}
