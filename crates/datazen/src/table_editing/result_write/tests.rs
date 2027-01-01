use super::{json, result_row, ResultChunk, WritableMapping};
use crate::connection::domain::NamespaceTarget;
use crate::execution::{
    ContextConfidence, ExecutionId, SessionContext, StatementResultSource, TransactionState,
};
use crate::shared::id::{ArtifactId, Counter};
use serde_json::Value;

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

#[test]
fn result_row_uses_the_same_statement_wire_order_even_across_legacy_chunks() {
    let chunks = [
        chunk(0, Some(json!({"kind":"rows","rows":[["sibling"]]}))),
        chunk(
            1,
            Some(json!({"kind":"statementMetadata","rows":[["not a row"]]})),
        ),
        chunk(
            1,
            Some(json!({"kind":"rows","rows":[["first"],[null,[],9223372036854775807_i64]]})),
        ),
        chunk(1, None),
        chunk(1, Some(json!({"kind":"rows","rows":[]}))),
        chunk(1, Some(json!({"rows":[["legacy kind omitted"]]}))),
        chunk(1, Some(json!({"kind":"rows","rows":"wrong shape"}))),
        chunk(1, Some(json!({"kind":"rows","rows":[["last"]]}))),
    ];
    let expected = [
        json!(["first"]),
        json!([null, [], 9223372036854775807_i64]),
        json!(["legacy kind omitted"]),
        json!(["last"]),
    ];
    for (index, row) in expected.iter().enumerate() {
        assert_eq!(result_row(&chunks, 1, index), Some(row));
    }
    assert_eq!(result_row(&chunks, 1, 4), None);
    assert_eq!(result_row(&chunks, 0, 0), Some(&json!(["sibling"])));
}
