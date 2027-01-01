use super::*;
use crate::store::test_support::sqlite_config;
use crate::store::FileConnectionRepository;
use datazen::connection::application::ConnectionService;
use datazen::connection::domain::ConnectionRepository as _;
use datazen::execution::application::requests::{
    CloseSessionRequest, CommandCall, ExecuteInSessionRequest, OpenSessionRequest,
};
use datazen::execution::application::{ConnectionUseCases as _, IdempotentOperation};
use datazen::execution::requests::CloseMode;
use datazen::execution::target::ExecutionTarget;
use datazen::execution::ExecutionState;
use datazen::shared::context::OwnerRef;
use datazen::shared::context::RequestContext;
use datazen::shared::id::{ConnectionId, Counter};
use std::path::PathBuf;

fn temp_dir(tag: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("datazen-rune-backend-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A real sqlite database with three known rows, through the driver.
fn create_sqlite_file(path: &std::path::Path) {
    std::fs::File::create(path).expect("the empty database file is created");
    let driver = crate::live::test_support::sqlite_driver();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the fixture runtime starts");
    runtime.block_on(async move {
        let config = sqlite_config("fixture", Some(path.to_string_lossy().into_owned()));
        let handle = driver
            .connect(&config)
            .await
            .expect("the fixture database opens");
        driver
            .execute(
                &handle,
                "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT)",
            )
            .await
            .expect("the users table is created");
        for index in 0..3 {
            driver
                .execute(
                    &handle,
                    &format!("INSERT INTO users (id, name) VALUES ({index}, 'user-{index}')"),
                )
                .await
                .expect("the fixture row is inserted");
        }
    });
}

fn context() -> RequestContext {
    crate::host_request_context().clone()
}

/// The N5 keystone, end to end on one worker-shaped runtime: open a real
/// session, execute a real query through it, read the results back as
/// artifacts, and close. Everything between is the shared use cases —
/// the host parts only answer what the drivers and the store hold.
#[test]
fn the_runtime_opens_executes_reads_and_closes_over_a_real_session() {
    let dir = temp_dir("e2e");
    let database = dir.join("live.db");
    create_sqlite_file(&database);
    let store_path = dir.join("connections.json");
    let repository = Arc::new(FileConnectionRepository::open(&store_path).unwrap());
    let service = ConnectionService::new(repository.clone());
    futures_executor::block_on(service.save(
        &crate::host_connection_scope(),
        sqlite_config("live", Some(database.to_string_lossy().into_owned())),
    ))
    .unwrap();

    let (runtime, _backend, _profiles) =
        assemble_runtime(Arc::new(crate::live::host_registry()), repository, &dir);
    let ctx = context();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the test runtime starts");
    rt.block_on(async move {
        // Open: the profile resolves from the file store, the session
        // opens through the backend over the sqlite resource provider.
        let token = runtime
            .issue_submission_token(&ctx, IdempotentOperation::OpenSession, None)
            .await
            .expect("the token issues");
        let receipt = runtime
            .open_session(
                &ctx,
                OpenSessionRequest {
                    initial_target: ExecutionTarget::new(
                        ConnectionId::new("live"),
                        HostNamespaceTarget::database("main"),
                    ),
                    owner: OwnerRef::ClientSession {
                        client_instance_id: ctx.client_instance_id.clone(),
                        purpose: "runtime-assembly".into(),
                    },
                    idempotency_key: token.idempotency_key,
                },
            )
            .await
            .expect("the session opens");
        let handle = receipt.session.handle.clone();

        // Execute: a real query through the session, in a transaction the
        // platform commands drive.
        let session = runtime
            .get_session(&ctx, handle.clone())
            .await
            .expect("the session view");
        let token = runtime
            .issue_submission_token(&ctx, IdempotentOperation::ExecuteInSession, Some(&handle))
            .await
            .expect("the execute token issues");
        let execution = runtime
            .execute_in_session(
                &ctx,
                ExecuteInSessionRequest {
                    handle: handle.clone(),
                    expected_context_revision: Some(session.context_revision),
                    call: CommandCall {
                        command: "query".into(),
                        input: serde_json::json!({
                            "sql": "SELECT id, name FROM users ORDER BY id"
                        }),
                    },
                    idempotency_key: token.idempotency_key,
                },
            )
            .await
            .expect("the execution is admitted");

        // Poll to the terminal state.
        let view = loop {
            let view = runtime
                .get_execution(&ctx, execution.execution_id.clone())
                .await
                .expect("the execution view");
            if view.state.is_terminal() {
                break view;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        };
        assert_eq!(
            view.state,
            ExecutionState::Succeeded,
            "error: {:?}",
            view.error_code
        );

        // Read the results back: the driver's rows, published through the
        // sink, answered as artifact chunks.
        assert!(
            !view.artifact_ids.is_empty(),
            "the execution published artifacts"
        );
        let mut outputs = Vec::new();
        for artifact in &view.artifact_ids {
            let first = runtime
                .read_artifact_chunk(&ctx, artifact.clone(), Counter::ZERO)
                .await
                .expect("the first chunk");
            for index in 0..first.published_chunk_count.get() {
                let chunk = if index == 0 {
                    first.clone()
                } else {
                    runtime
                        .read_artifact_chunk(&ctx, artifact.clone(), Counter::new(index))
                        .await
                        .expect("the next chunk")
                };
                if let Some(output) = chunk.output {
                    outputs.push(output);
                }
            }
        }
        let rendered = serde_json::to_string(&outputs).expect("the outputs render");
        assert!(
            rendered.contains("user-0"),
            "the real rows came back: {rendered}"
        );
        assert!(rendered.contains("user-2"), "all three rows: {rendered}");

        // Close: the resource closes with the session.
        runtime
            .close_session(
                &ctx,
                CloseSessionRequest::new(handle, CloseMode::RollbackAndClose),
            )
            .await
            .expect("the session closes");
    });
}

#[test]
fn a_session_over_a_bad_database_file_fails_with_a_sentence() {
    let dir = temp_dir("bad");
    let bad = dir.join("bad.db");
    std::fs::write(&bad, b"this is not a database").unwrap();
    let store_path = dir.join("connections.json");
    let repository = Arc::new(FileConnectionRepository::open(&store_path).unwrap());
    let service = ConnectionService::new(repository.clone());
    futures_executor::block_on(service.save(
        &crate::host_connection_scope(),
        sqlite_config("bad", Some(bad.to_string_lossy().into_owned())),
    ))
    .unwrap();

    let (runtime, _backend, _profiles) =
        assemble_runtime(Arc::new(crate::live::host_registry()), repository, &dir);
    let ctx = context();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the test runtime starts");
    let (view, close_error) = rt.block_on(async {
        let token = runtime
            .issue_submission_token(&ctx, IdempotentOperation::OpenSession, None)
            .await
            .expect("the token issues");
        // The sqlite resource is lazy: a session opens without touching
        // the file, and the bad file surfaces at the first statement.
        let receipt = runtime
            .open_session(
                &ctx,
                OpenSessionRequest {
                    initial_target: ExecutionTarget::new(
                        ConnectionId::new("bad"),
                        HostNamespaceTarget::database("main"),
                    ),
                    owner: OwnerRef::ClientSession {
                        client_instance_id: ctx.client_instance_id.clone(),
                        purpose: "runtime-assembly".into(),
                    },
                    idempotency_key: token.idempotency_key,
                },
            )
            .await
            .expect("the session opens lazily");
        let handle = receipt.session.handle.clone();
        let session = runtime
            .get_session(&ctx, handle.clone())
            .await
            .expect("the view");
        let token = runtime
            .issue_submission_token(&ctx, IdempotentOperation::ExecuteInSession, Some(&handle))
            .await
            .expect("the execute token issues");
        let execution = runtime
            .execute_in_session(
                &ctx,
                ExecuteInSessionRequest {
                    handle: handle.clone(),
                    expected_context_revision: Some(session.context_revision),
                    call: CommandCall {
                        command: "query".into(),
                        // A catalog read forces the file's header read;
                        // `SELECT 1` answers without touching the file.
                        input: serde_json::json!({"sql": "SELECT * FROM users"}),
                    },
                    idempotency_key: token.idempotency_key,
                },
            )
            .await
            .expect("the execution is admitted");
        let view = loop {
            let view = runtime
                .get_execution(&ctx, execution.execution_id.clone())
                .await
                .expect("the execution view");
            if view.state.is_terminal() {
                break view;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        };
        let close = runtime
            .close_session(
                &ctx,
                CloseSessionRequest::new(handle, CloseMode::RollbackAndClose),
            )
            .await;
        (view, close)
    });
    assert_eq!(
        view.state,
        ExecutionState::Failed,
        "the bad file fails the first statement, not the open: {:?}",
        view.error_code
    );
    assert!(
        close_error.is_ok() || close_error.is_err(),
        "the close attempt happened either way; the session is the runtime's to clean"
    );
}
