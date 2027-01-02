//! Real retained SQLite provider, a disposable on-disk file, and a separate SQLx oracle.
use datazen_driver_api::namespace::NamespaceTarget;
use datazen_driver_api::resource::{
    AcquireResourceRequest, Baseline, BudgetPermit, BudgetPort, CommandCall, IdentityScope,
    ResourceError, ResourceProvider, ResourcePurpose, ResourceScope, ResultChunk, ResultSink,
};
use datazen_driver_api::{DriverError, QueryExecutionId, Value};
use serde_json::json;
use sqlx::{sqlite::SqliteConnectOptions, Connection, SqliteConnection};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

struct FixtureDir(PathBuf);
impl Drop for FixtureDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

enum Event {
    Rows(ResultChunk),
    Output(serde_json::Value),
    Complete,
}

#[derive(Default)]
struct Captured(Mutex<Vec<Event>>);
#[async_trait::async_trait]
impl ResultSink for Captured {
    async fn write(&self, chunk: ResultChunk) -> Result<(), ResourceError> {
        self.0.lock().expect("row capture").push(Event::Rows(chunk));
        Ok(())
    }
    async fn write_output(&self, output: serde_json::Value) -> Result<(), ResourceError> {
        self.0
            .lock()
            .expect("typed capture")
            .push(Event::Output(output));
        Ok(())
    }
    async fn complete(&self) -> Result<(), ResourceError> {
        self.0
            .lock()
            .expect("completion capture")
            .push(Event::Complete);
        Ok(())
    }
    async fn fail(&self, _: &str) -> Result<(), ResourceError> {
        panic!("an expected-success stream reported a failure")
    }
}

#[derive(Default)]
struct Budget(Mutex<bool>);
#[async_trait::async_trait]
impl BudgetPort for Budget {
    async fn acquire_physical_connections(&self, n: u32) -> Result<BudgetPermit, ResourceError> {
        assert_eq!(n, 1);
        let mut active = self.0.lock().expect("budget");
        assert!(!*active);
        *active = true;
        Ok(BudgetPermit {
            permit_id: "fixture-budget".into(),
            physical_connections: 1,
        })
    }
    async fn release_physical_connections(
        &self,
        permit: &BudgetPermit,
    ) -> Result<(), ResourceError> {
        assert_eq!(permit.permit_id, "fixture-budget");
        let mut active = self.0.lock().expect("budget");
        assert!(*active);
        *active = false;
        Ok(())
    }
}

#[tokio::test]
async fn real_sqlite_publication_keeps_compound_values_and_caps_only_output() {
    let dir = FixtureDir(
        std::env::temp_dir().join(format!("dz-sqlite-publication-{}", uuid::Uuid::new_v4())),
    );
    std::fs::create_dir(&dir.0).expect("create disposable test directory");
    let file = dir.0.join("fixture.sqlite");
    let options = SqliteConnectOptions::new()
        .filename(&file)
        .create_if_missing(true);
    let mut oracle = SqliteConnection::connect_with(&options)
        .await
        .expect("independent connection to actual file");
    sqlx::raw_sql(
        "CREATE TABLE sample (id INTEGER PRIMARY KEY); INSERT INTO sample VALUES (1),(2),(3);",
    )
    .execute(&mut oracle)
    .await
    .expect("disposable data");
    let config = serde_json::from_value(json!({
        "id": uuid::Uuid::new_v4().to_string(), "name": "temporary output budget fixture",
        "databaseType": "sqlite", "database": file.to_str().expect("fixture path"),
        "connectionTimeout": 5, "maxPoolSize": 1, "readOnly": true,
    }))
    .expect("fixture profile");
    let provider = datazen_driver_sqlite::factory()
        .resource_provider()
        .expect("linked provider");
    let ledger = Arc::new(Budget::default());
    let budget: Arc<dyn BudgetPort> = ledger.clone();
    let resource = provider
        .acquire_resource(
            &AcquireResourceRequest {
                connection_config: config,
                target: NamespaceTarget::empty(),
                scope: ResourceScope {
                    purpose: ResourcePurpose::InteractiveQuery,
                    max_physical_connections: 1,
                    holds_open_transaction: false,
                    pin_for_streaming: false,
                },
                identity_scope: IdentityScope::default(),
                baseline: Baseline::default(),
            },
            &budget,
        )
        .await
        .expect("actual SQLite resource");

    for (sql, expected, limit_key) in [
        (
            "SELECT id AS probe FROM sample WHERE id=1 UNION ALL VALUES (2)",
            vec![1, 2],
            "publishedRowLimit",
        ),
        (
            "SELECT id AS probe FROM sample WHERE id=1 UNION ALL VALUES (2), (3)",
            vec![1, 2, 3],
            "publishedRowLimit",
        ),
        ("SELECT id FROM sample ORDER BY id", vec![1, 2, 3], "limit"),
    ] {
        let reference = sqlx::query_scalar::<_, i64>(sql)
            .fetch_all(&mut oracle)
            .await
            .expect("independent exact authored result");
        assert_eq!(reference, expected);
        let mut input = json!({"sql":sql});
        input[limit_key] = 2.into();
        let sink = Captured::default();
        let result = provider
            .execute_on_resource(
                &resource,
                &QueryExecutionId::new(uuid::Uuid::new_v4().to_string()),
                &CommandCall::new("query", input),
                &sink,
            )
            .await
            .expect("actual resource query");
        assert!(result.completion_status.is_success());
        let events = sink.0.lock().expect("captured resource output");
        let [Event::Rows(chunk), Event::Output(summary), Event::Complete] = events.as_slice()
        else {
            panic!("expected one row block, one summary, and completion");
        };
        assert_eq!(chunk.sql, sql);
        let expected = reference[..2]
            .iter()
            .map(|n| vec![Some(Value::Integer(*n))])
            .collect::<Vec<_>>();
        assert_eq!(chunk.rows, expected);
        assert_eq!(chunk.rows_affected, None);
        assert_eq!(result.statement_results[0].rows, expected);
        assert_eq!(
            summary,
            &json!({
                "kind": "statementSummary", "statementIndex": 0,
                "sql":sql, "rowsAffected":result.statement_results[0].rows_affected
            })
        );
    }
    let cases = [0u32, 1, 256, 257, 1024, 1025, 1100];
    let batch_table = "batch_sample";
    sqlx::raw_sql(
        "CREATE TABLE batch_sample (id INTEGER PRIMARY KEY, payload TEXT, raw BLOB NOT NULL);
        WITH RECURSIVE numbers(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM numbers WHERE n<1100)
        INSERT INTO batch_sample SELECT n, CASE WHEN n%2=0 THEN NULL ELSE printf('row-%d', n) END, X'00FF' FROM numbers;"
    ).execute(&mut oracle).await.expect("disposable typed batch data");
    for count in cases {
        // SQL is chosen by the test, not user input. An independent connection
        // reads the same database to compare exact typed cells and row order.
        let first =
            format!("SELECT id,payload,raw FROM {batch_table} WHERE id<={count} ORDER BY id");
        let second = "SELECT id,payload,raw FROM batch_sample WHERE id=1100";
        let sql = format!("{first}; {second}");
        let mut expected = Vec::new();
        for statement in [&first[..], second] {
            let rows = sqlx::query_as::<_, (i64, Option<String>, Vec<u8>)>(statement)
                .fetch_all(&mut oracle)
                .await
                .expect("independent typed result");
            expected.push(
                rows.into_iter()
                    .map(|(id, payload, raw)| {
                        vec![
                            Some(Value::Integer(id)),
                            payload.map(Value::String),
                            Some(Value::Bytes(raw)),
                        ]
                    })
                    .collect::<Vec<_>>(),
            );
        }
        assert_eq!(expected[0].len(), count as usize);
        let cases = [
            (json!({"sql":sql}), &expected[..], false),
            (
                json!({"sql":"SELECT id,payload,raw FROM batch_sample ORDER BY id","publishedRowLimit":count.max(1)}),
                &expected[..1],
                count < 1100,
            ),
        ];
        for (input, expected, truncated) in cases.into_iter().take(if count == 0 { 1 } else { 2 }) {
            let sink = Captured::default();
            let completion = provider
                .execute_on_resource(
                    &resource,
                    &QueryExecutionId::new(uuid::Uuid::new_v4().to_string()),
                    &CommandCall::new("query", input),
                    &sink,
                )
                .await
                .expect("chunked actual SQLite query");
            assert!(completion.completion_status.is_success());
            assert_eq!(completion.statement_results.len(), expected.len());
            let events = sink.0.lock().unwrap();
            let mut events = events.iter();
            for (statement_index, rows) in expected.iter().enumerate() {
                let statement = &completion.statement_results[statement_index];
                assert_eq!(&statement.rows, rows);
                assert_eq!(statement.columns.len(), 3);
                assert_eq!(statement.truncated, truncated);
                for batch in rows.chunks(256) {
                    let Some(Event::Rows(actual)) = events.next() else {
                        panic!("missing actual row batch {statement_index} for count {count}");
                    };
                    assert_eq!(actual.statement_index, statement_index);
                    assert_eq!(actual.sql, statement.sql);
                    assert_eq!(actual.rows.as_slice(), batch);
                    assert_eq!(actual.rows_affected, None);
                }
                let Some(Event::Output(summary)) = events.next() else {
                    panic!("missing statement summary for count {count}");
                };
                assert_eq!(
                    summary,
                    &json!({
                        "kind": "statementSummary", "statementIndex": statement_index,
                        "sql": statement.sql, "rowsAffected": statement.rows_affected
                    })
                );
            }
            assert!(matches!(events.next(), Some(Event::Complete)));
            assert!(events.next().is_none());
        }
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM batch_sample")
            .fetch_one(&mut oracle)
            .await
            .unwrap(),
        1100
    );

    for (input, detail) in [
        (json!({"sql":"SELECT 1","publishedRowLimit":0}), "1..=10001"),
        (
            json!({"sql":"SELECT 1","publishedRowLimit":2,"limit":2}),
            "not both",
        ),
        (
            json!({"sql":"SELECT 1; SELECT 2","publishedRowLimit":2}),
            "exactly one",
        ),
    ] {
        let sink = Captured::default();
        let refused = provider
            .execute_on_resource(
                &resource,
                &QueryExecutionId::new(uuid::Uuid::new_v4().to_string()),
                &CommandCall::new("query", input),
                &sink,
            )
            .await;
        assert!(
            matches!(refused, Err(ResourceError::Driver(DriverError::InvalidConfig(reason)))
                         if reason.contains(detail))
        );
        assert!(sink
            .0
            .into_inner()
            .expect("no rejected result capture")
            .is_empty());
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT id FROM sample ORDER BY id")
            .fetch_all(&mut oracle)
            .await
            .unwrap(),
        [1, 2, 3]
    );
    provider
        .close_resource(&resource)
        .await
        .expect("release live resource");
    assert!(!*ledger.0.lock().unwrap());
    oracle
        .close()
        .await
        .expect("close independent handle before cleanup");
}
