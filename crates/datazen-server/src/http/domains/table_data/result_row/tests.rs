use super::*;
use datazen::connection::domain::NamespaceTarget;
use datazen::execution::{
    ContextConfidence, ExecutionId, SessionContext, StatementResultSource, TransactionState,
    WritableMapping,
};
use datazen::shared::error::ApiErrorCode;
use datazen::shared::id::{
    AuthenticationSessionId, ClientInstanceId, Counter, OrganizationId, PrincipalId, RequestId,
};
use serde_json::json;
use std::{collections::VecDeque, sync::Mutex};

fn context() -> RequestContext {
    RequestContext::new(
        OrganizationId::new("test-organization"),
        PrincipalId::new("test-owner"),
        Some(AuthenticationSessionId::new("test-login")),
        ClientInstanceId::new("test-client"),
        RequestId::new("test-request"),
        None,
    )
}
fn chunk(
    artifact: &str,
    index: u64,
    count: u64,
    statement: u32,
    output: Option<Value>,
    rows: Vec<Value>,
) -> ResultChunk {
    ResultChunk {
        artifact_id: ArtifactId::new(artifact),
        chunk_index: Counter::new(index),
        byte_offset: Counter::ZERO,
        columns: json!([]),
        rows,
        output,
        source: StatementResultSource {
            execution_id: ExecutionId::new("test-execution"),
            statement_index: statement,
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
        published_chunk_count: Counter::new(count),
        published_byte_length: Counter::ZERO,
        complete: true,
    }
}

fn old_statement_rows_reference(chunks: &[ResultChunk], statement_index: u32) -> Vec<Value> {
    let mut rows = Vec::new();
    for chunk in chunks {
        if chunk.source.statement_index != statement_index {
            continue;
        }
        match chunk
            .output
            .as_ref()
            .and_then(|output| output.get("kind"))
            .and_then(Value::as_str)
        {
            Some("rows") => {
                if let Some(batch) = chunk
                    .output
                    .as_ref()
                    .and_then(|output| output.get("rows"))
                    .and_then(Value::as_array)
                {
                    rows.extend(batch.iter().cloned());
                }
            }
            _ => rows.extend(chunk.rows.iter().cloned()),
        }
    }
    rows
}

async fn old_read_statement_row_reference(
    reader: &dyn ArtifactChunkReader,
    ctx: &RequestContext,
    artifacts: &[ArtifactId],
    statement_index: u32,
    row_index: usize,
) -> Result<Option<Value>, ApiError> {
    let mut chunks = Vec::new();
    for artifact in artifacts {
        let first = reader.read_chunk(ctx, artifact, Counter::ZERO).await?;
        for index in 0..first.published_chunk_count.get() {
            let chunk = if index == 0 {
                first.clone()
            } else {
                reader
                    .read_chunk(ctx, artifact, Counter::new(index))
                    .await?
            };
            chunks.push(chunk);
        }
    }
    Ok(old_statement_rows_reference(&chunks, statement_index)
        .get(row_index)
        .cloned())
}

fn mixed_pages() -> Vec<ResultChunk> {
    vec![
        chunk(
            "a",
            0,
            4,
            2,
            Some(json!({"kind":"rows","rows":[["first"], ["second"]]})),
            vec![json!(["typed decoy"])],
        ),
        chunk(
            "a",
            1,
            4,
            1,
            Some(json!({"kind":"rows","rows":[["different statement"]]})),
            vec![],
        ),
        chunk(
            "a",
            2,
            4,
            2,
            Some(json!({"kind":"rows","rows":{"bad":true}})),
            vec![json!(["malformed row channel has no typed fallback"])],
        ),
        chunk(
            "a",
            3,
            4,
            2,
            Some(json!({"kind":"statementMetadata","rows":[["output decoy"]]})),
            vec![json!(["third"])],
        ),
        chunk(
            "b",
            0,
            4,
            2,
            Some(json!({"kind":"rows","rows":[["fourth", 9223372036854775807_i64, null], null]})),
            vec![],
        ),
        chunk(
            "b",
            1,
            4,
            2,
            Some(json!({"kind":"rows"})),
            vec![json!(["missing row channel has no typed fallback"])],
        ),
        chunk(
            "b",
            2,
            4,
            2,
            Some(json!({"rows":[["no kind means typed fallback"]]})),
            vec![json!(["fifth"])],
        ),
        chunk("b", 3, 4, 2, None, vec![json!(["sixth"])]),
    ]
}

fn observe(chunks: Vec<ResultChunk>, statement: u32, mut index: usize) -> Option<Value> {
    let mut row = None;
    for chunk in chunks {
        row = row.or_else(|| take_statement_row(chunk, statement, &mut index));
    }
    row
}

#[test]
fn consumes_only_requested_ordinal_and_matches_old_channel_and_statement_selection() {
    let chunks = mixed_pages();
    let expected = vec![
        json!(["first"]),
        json!(["second"]),
        json!(["third"]),
        json!(["fourth", 9223372036854775807_i64, null]),
        Value::Null,
        json!(["fifth"]),
        json!(["sixth"]),
    ];
    assert_eq!(old_statement_rows_reference(&chunks, 2), expected);
    for i in 0..=expected.len() {
        assert_eq!(observe(chunks.clone(), 2, i), expected.get(i).cloned());
    }
    assert_eq!(
        observe(chunks.clone(), 1, 0),
        Some(json!(["different statement"]))
    );
    assert_eq!(observe(chunks.clone(), 99, 0), None);
    assert_eq!(observe(chunks, 2, usize::MAX), None);
}

#[test]
fn selected_large_row_is_moved_not_cloned_and_surplus_rows_are_not_retained() {
    let frame = chunk(
        "large",
        0,
        1,
        2,
        Some(
            json!({"kind":"rows","rows":(0..1000).map(|i|json!([i, "x".repeat(4096)])).collect::<Vec<_>>()}),
        ),
        vec![],
    );
    let payload = frame.output.as_ref().unwrap()["rows"][632][1]
        .as_str()
        .unwrap();
    let address = payload.as_ptr();
    let expected = old_statement_rows_reference(std::slice::from_ref(&frame), 2).swap_remove(632);
    let observed = observe(vec![frame], 2, 632).unwrap();
    assert_eq!(observed, expected);
    assert_eq!(observed[1].as_str().unwrap().as_ptr(), address);
}

type Page = (&'static str, u64, Result<ResultChunk, ApiError>);
struct AuthorizedFixture {
    expected_context: RequestContext,
    pages: Mutex<VecDeque<Page>>,
    reads: Mutex<Vec<(String, u64)>>,
}
#[async_trait::async_trait]
impl ArtifactChunkReader for AuthorizedFixture {
    async fn read_chunk(
        &self,
        ctx: &RequestContext,
        artifact: &ArtifactId,
        index: Counter,
    ) -> Result<ResultChunk, ApiError> {
        assert_eq!(ctx, &self.expected_context);
        let (expected_artifact, expected_index, response) =
            self.pages.lock().unwrap().pop_front().unwrap();
        assert_eq!(
            (artifact.as_str(), index.get()),
            (expected_artifact, expected_index)
        );
        self.reads
            .lock()
            .unwrap()
            .push((artifact.as_str().to_owned(), index.get()));
        response
    }
}

#[tokio::test]
async fn skips_zero_publication_and_reads_every_authorized_page_in_original_order() {
    let ctx = context();
    let empty = chunk(
        "empty",
        0,
        0,
        2,
        None,
        vec![json!(["zero publication ignored"])],
    );
    let pages = std::iter::once(("empty", 0, Ok(empty)))
        .chain(mixed_pages().into_iter().map(|frame| {
            let name = match frame.artifact_id.as_str() {
                "a" => "a",
                "b" => "b",
                _ => unreachable!(),
            };
            (name, frame.chunk_index.get(), Ok(frame))
        }))
        .collect::<VecDeque<_>>();
    let expected_reads = pages
        .iter()
        .map(|(a, i, _)| ((*a).to_owned(), *i))
        .collect::<Vec<_>>();
    let artifacts = ["empty", "a", "b"].map(ArtifactId::new);
    let expected = Some(json!(["fourth", 9223372036854775807_i64, null]));
    for old in [true, false] {
        let reader = AuthorizedFixture {
            expected_context: ctx.clone(),
            pages: Mutex::new(pages.clone()),
            reads: Mutex::default(),
        };
        let actual = if old {
            old_read_statement_row_reference(&reader, &ctx, &artifacts, 2, 3)
                .await
                .unwrap()
        } else {
            read_statement_row(&reader, &ctx, &artifacts, 2, 3)
                .await
                .unwrap()
        };
        assert_eq!(actual, expected);
        assert!(reader.pages.lock().unwrap().is_empty());
        assert_eq!(*reader.reads.lock().unwrap(), expected_reads);
    }
}

#[tokio::test]
async fn later_authorized_read_failure_precedes_valid_malformed_or_missing_selected_row() {
    for selected in [json!(["valid"]), json!({"not":"a value row"}), Value::Null] {
        for index in [0, 99] {
            for code in [
                ApiErrorCode::PermissionDenied,
                ApiErrorCode::ServiceUnavailable,
            ] {
                let ctx = context();
                let failed = ApiError::new(code, "late scoped read failure")
                    .with_request_id(Some(ctx.request_id.clone()));
                let reader = AuthorizedFixture {
                    expected_context: ctx.clone(),
                    pages: Mutex::new(VecDeque::from([
                        (
                            "first",
                            0,
                            Ok(chunk("first", 0, 2, 2, None, vec![selected.clone()])),
                        ),
                        ("first", 1, Err(failed.clone())),
                        (
                            "unread",
                            0,
                            Ok(chunk(
                                "unread",
                                0,
                                1,
                                2,
                                None,
                                vec![json!(["must not read after refusal"])],
                            )),
                        ),
                    ])),
                    reads: Mutex::default(),
                };
                let err = read_statement_row(
                    &reader,
                    &ctx,
                    &[ArtifactId::new("first"), ArtifactId::new("unread")],
                    2,
                    index,
                )
                .await
                .unwrap_err();
                assert_eq!(err, failed);
                assert_eq!(
                    *reader.reads.lock().unwrap(),
                    vec![("first".into(), 0), ("first".into(), 1)]
                );
                assert_eq!(reader.pages.lock().unwrap().len(), 1);
            }
        }
    }
}
