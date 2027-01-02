use super::{
    json, preserve_original_chunk, visit_artifact_chunks, ArtifactChunkReader, ResultChunk,
    ResultWriteError, WritableMapping,
};
use crate::connection::domain::NamespaceTarget;
use crate::execution::{
    ContextConfidence, ExecutionId, SessionContext, StatementResultSource, TransactionState,
};
use crate::shared::{
    context::RequestContext,
    error::{ApiError, ApiErrorCode},
    id::{ArtifactId, ClientInstanceId, Counter, OrganizationId, PrincipalId, RequestId},
};
use serde_json::Value;
use std::{collections::VecDeque, sync::Mutex};

fn chunk(statement_index: u32, output: Option<Value>) -> ResultChunk {
    ResultChunk {
        artifact_id: ArtifactId::new("test-only"),
        chunk_index: Counter::ZERO,
        byte_offset: Counter::ZERO,
        columns: json!([]),
        rows: Vec::new(),
        published_chunk_count: Counter::new(1),
        published_byte_length: Counter::ZERO,
        output,
        source: StatementResultSource {
            execution_id: ExecutionId::new("test-execution-only"),
            statement_index,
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

fn observe(
    chunks: Vec<ResultChunk>,
    statement: u32,
    mut index: usize,
) -> (Option<ResultChunk>, Option<Value>) {
    let (mut metadata, mut row) = (None, None);
    for chunk in chunks {
        preserve_original_chunk(chunk, statement, &mut index, &mut metadata, &mut row);
    }
    (metadata, row)
}

fn metadata(statement: u32, label: &str, verified: bool) -> ResultChunk {
    let mut frame = chunk(
        statement,
        Some(json!({
            "kind":"statementMetadata", "columns":[{"name":label}], "rows":[["not a row"]],
        })),
    );
    if verified {
        frame.source.writable_mapping = WritableMapping::Verified;
    }
    frame
}

#[test]
fn selects_first_verified_metadata_and_the_original_row_in_order() {
    let chunks = vec![
        metadata(0, "irrelevant verified metadata", true),
        chunk(
            0,
            Some(json!({"kind":"rows","rows":[["different statement"]]})),
        ),
        metadata(1, "not verified", false),
        chunk(
            1,
            Some(json!({"kind":"rows","rows":[["first"],[null,[],9223372036854775807_i64]]})),
        ),
        chunk(1, None),
        chunk(1, Some(json!({"kind":"rows","rows":[]}))),
        chunk(1, Some(json!({"rows":[["legacy kind omitted"]]}))),
        chunk(1, Some(json!({"kind":"rows","rows":"wrong shape"}))),
        metadata(1, "first verified", true),
        chunk(1, Some(json!({"kind":"rows","rows":[null,["last"]]}))),
        metadata(1, "later verified must not replace first", true),
    ];
    let expected = [
        json!(["first"]),
        json!([null, [], 9223372036854775807_i64]),
        json!(["legacy kind omitted"]),
        Value::Null,
        json!(["last"]),
    ];
    for (index, expected) in expected.into_iter().enumerate() {
        let (proof, row) = observe(chunks.clone(), 1, index);
        assert_eq!(
            proof.unwrap().output.unwrap()["columns"][0]["name"],
            "first verified"
        );
        assert_eq!(row, Some(expected));
    }
    assert!(observe(chunks.clone(), 1, 5).1.is_none());
    assert_eq!(
        observe(chunks.clone(), 0, 0).1,
        Some(json!(["different statement"]))
    );
    let (proof, row) = observe(chunks, 2, 0);
    assert!(proof.is_none());
    assert!(row.is_none());
}

#[test]
fn selected_row_reuses_its_owned_storage_instead_of_duplicating_it() {
    let frame = chunk(1, Some(json!({"kind":"rows","rows":[["first"],["next"]]})));
    let address = frame.output.as_ref().unwrap()["rows"][1][0]
        .as_str()
        .unwrap()
        .as_ptr();
    let (proof, row) = observe(vec![frame], 1, 1);
    assert!(proof.is_none());
    let row = row.unwrap();
    assert_eq!(row, json!(["next"]));
    assert_eq!(row[0].as_str().unwrap().as_ptr(), address);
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
        self.reads
            .lock()
            .unwrap()
            .push((artifact.as_str().to_owned(), index.get()));
        let (expected_artifact, expected_index, response) =
            self.pages.lock().unwrap().pop_front().unwrap();
        assert_eq!(
            (artifact.as_str(), index.get()),
            (expected_artifact, expected_index)
        );
        response
    }
}

fn with_count(mut frame: ResultChunk, count: u64) -> ResultChunk {
    frame.published_chunk_count = Counter::new(count);
    frame
}

async fn traverse(fail_tail: bool) {
    let expected_context = RequestContext::new(
        OrganizationId::new("test-org"),
        PrincipalId::new("test-owner"),
        None,
        ClientInstanceId::new("test-client"),
        RequestId::new("test-request"),
        None,
    );
    let tail_success = || chunk(1, Some(json!({"kind":"rows","rows":[["not selected"]]})));
    let reader = AuthorizedFixture {
        expected_context: expected_context.clone(),
        pages: Mutex::new(VecDeque::from([
            (
                "empty",
                0,
                Ok(with_count(
                    metadata(1, "zero publication must not be observed", true),
                    0,
                )),
            ),
            (
                "first",
                0,
                Ok(with_count(
                    chunk(1, Some(json!({"rows":[["selected"]]}))),
                    2,
                )),
            ),
            ("first", 1, Ok(metadata(1, "owner proof", true))),
            (
                "second",
                0,
                Ok(with_count(metadata(1, "later proof", true), 2)),
            ),
            (
                "second",
                1,
                if fail_tail {
                    Err(ApiError::new(
                        ApiErrorCode::PermissionDenied,
                        "tail read authorization denied",
                    ))
                } else {
                    Ok(tail_success())
                },
            ),
            ("last", 0, Ok(tail_success())),
        ])),
        reads: Mutex::default(),
    };
    let (mut metadata, mut row) = (None, None);
    let mut remaining = 0;
    let result = visit_artifact_chunks(
        &reader,
        &expected_context,
        &["empty", "first", "second", "last"].map(ArtifactId::new),
        |chunk| preserve_original_chunk(chunk, 1, &mut remaining, &mut metadata, &mut row),
    )
    .await
    .map_err(ResultWriteError::from);
    assert_eq!(
        metadata.unwrap().output.unwrap()["columns"][0]["name"],
        "owner proof"
    );
    assert_eq!(row, Some(json!(["selected"])));
    let mut expected = vec![
        ("empty", 0),
        ("first", 0),
        ("first", 1),
        ("second", 0),
        ("second", 1),
    ];
    if fail_tail {
        let Err(ResultWriteError::Runtime(error)) = result else {
            panic!(
                "a late denied page must fail even after the requested row and proof were found"
            );
        };
        assert_eq!(error.code, ApiErrorCode::PermissionDenied);
        assert_eq!(error.message, "tail read authorization denied");
    } else {
        assert!(result.is_ok());
        expected.push(("last", 0));
    }
    let reads = reader.reads.lock().unwrap();
    let observed: Vec<_> = reads
        .iter()
        .map(|(artifact, index)| (artifact.as_str(), *index))
        .collect();
    assert_eq!(observed, expected);
    assert_eq!(reader.pages.lock().unwrap().len(), usize::from(fail_tail));
}

#[tokio::test]
async fn even_after_finding_the_row_visit_every_available_authorized_chunk() {
    traverse(false).await;
}

#[tokio::test]
async fn a_denied_tail_chunk_fails_the_traversal_without_visiting_another_artifact() {
    traverse(true).await;
}

#[tokio::test]
async fn owned_visitor_does_not_duplicate_first_chunk_or_skip_a_denied_first_read() {
    let context = RequestContext::new(
        OrganizationId::new("test-org"),
        PrincipalId::new("test-owner"),
        None,
        ClientInstanceId::new("test-client"),
        RequestId::new("test-request"),
        None,
    );
    let first = with_count(chunk(0, Some(json!({"rows":[["owned text"]]}))), 1);
    let address = first.output.as_ref().unwrap()["rows"][0][0]
        .as_str()
        .unwrap()
        .as_ptr();
    let reader = AuthorizedFixture {
        expected_context: context.clone(),
        pages: Mutex::new(VecDeque::from([
            ("first", 0, Ok(first)),
            (
                "denied",
                0,
                Err(ApiError::new(
                    ApiErrorCode::PermissionDenied,
                    "first read denied",
                )),
            ),
            ("never", 0, Ok(chunk(0, None))),
        ])),
        reads: Mutex::default(),
    };
    let mut outputs = Vec::new();
    let error = visit_artifact_chunks(
        &reader,
        &context,
        &["first", "denied", "never"].map(ArtifactId::new),
        |chunk| outputs.push(chunk.output.unwrap()),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ApiErrorCode::PermissionDenied);
    assert_eq!(error.message, "first read denied");
    assert_eq!(outputs.len(), 1);
    assert_eq!(outputs[0]["rows"][0][0].as_str().unwrap().as_ptr(), address);
    assert_eq!(
        reader.reads.lock().unwrap().as_slice(),
        &[("first".into(), 0), ("denied".into(), 0)]
    );
    assert_eq!(reader.pages.lock().unwrap().len(), 1);
}
