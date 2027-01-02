use super::{
    accumulate_output, finish_statement_results, read_workflow_outputs, ArtifactChunkReader,
    RequestContext, WorkflowError,
};
use crate::connection::domain::NamespaceTarget;
use crate::execution::{
    ContextConfidence, ExecutionId, ResultChunk, SessionContext, StatementResultSource,
    TransactionState, WritableMapping,
};
use crate::shared::{
    error::{ApiError, ApiErrorCode},
    id::{ArtifactId, ClientInstanceId, Counter, OrganizationId, PrincipalId, RequestId},
};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::Mutex,
    time::Duration,
};

#[test]
fn original_raw_statement_shape_order_and_missing_fields_are_preserved() {
    let mut statements = BTreeMap::new();
    let mut direct = None;
    for value in [
        json!({"kind":"rows","statementIndex":4,"sql":"SELECT 中文","rows":[[9223372036854775807_i64,null,{"raw": [0,255]}],[true]],"rowsAffected":0}),
        json!({"kind":"unknown","statementIndex":1,"rows":["ignore"]}),
        json!({"kind":"statementMetadata","statementIndex":4,"columns":[{"name":"first"}],"truncated":true}),
        json!({"kind":"rows","statementIndex":4,"rows":{"bad":"shape"},"rowsAffected":null}),
        json!({"kind":"statementColumns","statementIndex":4,"truncated":"invalid"}),
        json!({"kind":"statementSummary","statementIndex":4,"sql":"SELECT final","rowsAffected":"legacy raw count"}),
        json!({"kind":"rows","statementIndex":4,"rows":[["late"]]}),
        json!({"kind":"rows","statementIndex":"4","rows":[["not accepted"]]}),
        json!(null),
    ] {
        accumulate_output(value, &mut statements, &mut direct);
    }
    assert!(direct.is_none());
    assert_eq!(
        finish_statement_results(statements, 17),
        json!({
            "results":[{
                "sql":"", "columns":[], "rows":[], "executionTimeMs":0, "truncated":false
            },{
                "sql":"SELECT final", "columns":null, "rows":[[9223372036854775807_i64,null,{"raw":[0,255]}],[true],["late"]],
                "executionTimeMs":0, "truncated":true, "rowsAffected":"legacy raw count"
            }], "totalTimeMs":17
        })
    );
}

#[test]
fn owned_rows_columns_and_direct_command_are_not_duplicated() {
    let row = json!({"kind":"rows","statementIndex":0,"rows":[["owned row 中文"]]});
    let col =
        json!({"kind":"statementColumns","statementIndex":0,"columns":[{"name":"owned column"}]});
    let row_address = row["rows"][0][0].as_str().unwrap().as_ptr();
    let col_address = col["columns"][0]["name"].as_str().unwrap().as_ptr();
    let mut statements = BTreeMap::new();
    let mut direct = None;
    accumulate_output(row, &mut statements, &mut direct);
    accumulate_output(col, &mut statements, &mut direct);
    let command = json!({"kind":"commandResult","data":{"item":"owned command"}});
    let cmd_address = command["data"]["item"].as_str().unwrap().as_ptr();
    accumulate_output(command, &mut statements, &mut direct);
    assert_eq!(
        direct.as_ref().unwrap()["item"].as_str().unwrap().as_ptr(),
        cmd_address
    );
    accumulate_output(
        json!({"kind":"commandResult"}),
        &mut statements,
        &mut direct,
    );
    assert_eq!(
        direct,
        Some(Value::Null),
        "last direct command wins even without data"
    );
    let result = finish_statement_results(statements, 1);
    assert_eq!(
        result["results"][0]["rows"][0][0]
            .as_str()
            .unwrap()
            .as_ptr(),
        row_address
    );
    assert_eq!(
        result["results"][0]["columns"][0]["name"]
            .as_str()
            .unwrap()
            .as_ptr(),
        col_address
    );
}

type Page = (&'static str, u64, Result<ResultChunk, ApiError>);
struct Reader {
    context: RequestContext,
    pages: Mutex<VecDeque<Page>>,
    reads: Mutex<Vec<(String, u64)>>,
}

#[async_trait::async_trait]
impl ArtifactChunkReader for Reader {
    async fn read_chunk(
        &self,
        ctx: &RequestContext,
        artifact: &ArtifactId,
        index: Counter,
    ) -> Result<ResultChunk, ApiError> {
        assert_eq!(ctx, &self.context);
        self.reads
            .lock()
            .unwrap()
            .push((artifact.as_str().to_owned(), index.get()));
        let (which, expected_index, response) = self.pages.lock().unwrap().pop_front().unwrap();
        assert_eq!((artifact.as_str(), index.get()), (which, expected_index));
        response
    }
}

fn context() -> RequestContext {
    RequestContext::new(
        OrganizationId::new("test-org"),
        PrincipalId::new("test-owner"),
        None,
        ClientInstanceId::new("test-client"),
        RequestId::new("test-request"),
        None,
    )
}

fn chunk(artifact: &str, index: u64, count: u64, output: Option<Value>) -> ResultChunk {
    ResultChunk {
        artifact_id: ArtifactId::new(artifact),
        chunk_index: Counter::new(index),
        byte_offset: Counter::ZERO,
        columns: json!([]),
        rows: vec![],
        published_chunk_count: Counter::new(count),
        published_byte_length: Counter::ZERO,
        output,
        source: StatementResultSource {
            execution_id: ExecutionId::new("fixture-execution"),
            statement_index: 0,
            context: SessionContext {
                namespace: NamespaceTarget::default(),
                search_path: None,
                effective_identity: None,
                transaction_state: TransactionState::Unknown,
                autocommit: None,
                confidence: ContextConfidence::Unknown,
            },
            relation: None,
            writable_mapping: WritableMapping::ReadOnly,
        },
        complete: true,
    }
}

fn read_error(error: ApiError) -> WorkflowError {
    WorkflowError::SqlResultRead {
        execution_id: "fixture-execution".into(),
        effects: "Completed".into(),
        code: format!("{:?}", error.code),
    }
}
fn timeout() -> WorkflowError {
    WorkflowError::SqlResultRead {
        execution_id: "fixture-execution".into(),
        effects: "Completed".into(),
        code: "ArtifactReadTimeout".into(),
    }
}

#[tokio::test]
async fn late_denial_preserves_terminal_effect_and_all_tail_order() {
    for denied in [true, false] {
        let context = context();
        let first = chunk(
            "a",
            0,
            2,
            Some(json!({"kind":"rows","statementIndex":1,"rows":[["first owned"]]})),
        );
        let address = first.output.as_ref().unwrap()["rows"][0][0]
            .as_str()
            .unwrap()
            .as_ptr();
        let reader = Reader {
            context: context.clone(),
            pages: Mutex::new(VecDeque::from([
                (
                    "empty",
                    0,
                    Ok(chunk(
                        "empty",
                        0,
                        0,
                        Some(json!({"kind":"commandResult","data":"decoy"})),
                    )),
                ),
                ("a", 0, Ok(first)),
                (
                    "a",
                    1,
                    Ok(chunk(
                        "a",
                        1,
                        1,
                        Some(json!({"kind":"commandResult","data":"early"})),
                    )),
                ),
                (
                    "b",
                    0,
                    if denied {
                        Err(ApiError::new(ApiErrorCode::PermissionDenied, "tail denied"))
                    } else {
                        Ok(chunk("b", 0, 1, Some(json!({"kind":"commandResult"}))))
                    },
                ),
            ])),
            reads: Mutex::default(),
        };
        let result = read_workflow_outputs(
            &reader,
            &context,
            &["empty", "a", "b"].map(ArtifactId::new),
            tokio::time::Instant::now() + Duration::from_secs(5),
            read_error,
            timeout,
        )
        .await;
        assert_eq!(
            reader.reads.lock().unwrap().as_slice(),
            &[
                ("empty".to_owned(), 0),
                ("a".to_owned(), 0),
                ("a".to_owned(), 1),
                ("b".to_owned(), 0)
            ]
        );
        assert!(reader.pages.lock().unwrap().is_empty());
        if denied {
            assert!(
                matches!(result,Err(WorkflowError::SqlResultRead{execution_id,effects,code}) if execution_id=="fixture-execution" && effects=="Completed" && code=="PermissionDenied")
            );
        } else {
            let (statements, direct) = result.unwrap();
            assert_eq!(direct, Some(Value::Null));
            assert_eq!(
                statements[&1]["rows"][0][0].as_str().unwrap().as_ptr(),
                address
            );
        }
    }
}

#[tokio::test]
async fn elapsed_result_deadline_never_finishes_early_command_or_reads_later_chunk() {
    let ctx = context();
    let reader = Reader {
        context: ctx.clone(),
        pages: Mutex::new(VecDeque::from([
            (
                "a",
                0,
                Ok(chunk(
                    "a",
                    0,
                    2,
                    Some(json!({"kind":"commandResult","data":"not a success"})),
                )),
            ),
            ("a", 1, Ok(chunk("a", 1, 2, None))),
        ])),
        reads: Mutex::default(),
    };
    let result = read_workflow_outputs(
        &reader,
        &ctx,
        &[ArtifactId::new("a")],
        tokio::time::Instant::now(),
        read_error,
        timeout,
    )
    .await;
    assert!(
        matches!(result,Err(WorkflowError::SqlResultRead{execution_id,effects,code}) if execution_id=="fixture-execution" && effects=="Completed" && code=="ArtifactReadTimeout")
    );
    assert!(reader.reads.lock().unwrap().len() <= 1);
    assert!(reader.pages.lock().unwrap().len() >= 1);
}
