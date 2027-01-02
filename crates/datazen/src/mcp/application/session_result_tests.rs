use super::*;
use crate::execution::{
    ContextConfidence, ExecutionId, SessionContext, StatementResultSource, TransactionState,
    WritableMapping,
};
use serde_json::{json, Value};

fn chunk(output: Option<Value>, columns: Value, rows: Vec<Value>) -> ResultChunk {
    ResultChunk {
        artifact_id: ArtifactId::new("fixture-artifact"),
        chunk_index: Counter::ZERO,
        byte_offset: Counter::ZERO,
        columns,
        rows,
        published_chunk_count: Counter::new(1),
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

#[test]
fn exact_cap_only_stops_on_excess_and_retains_order() {
    for size in [0, 1, 199, 200, 201, 256] {
        for explicit in [false, true] {
            let incoming: Vec<_> = (0..size).map(|i| json!([i])).collect();
            let mut columns = Value::Null;
            let mut rows = Vec::new();
            let mut truncated = false;
            let page = if explicit {
                chunk(
                    Some(json!({"kind":"rows","rows":incoming})),
                    Value::Null,
                    vec![],
                )
            } else {
                chunk(None, Value::Null, incoming)
            };
            let overflow = consume_result_chunk(page, &mut columns, &mut rows, &mut truncated);
            assert_eq!(overflow, size > MCP_SESSION_ROW_LIMIT);
            assert_eq!(rows.len(), size.min(MCP_SESSION_ROW_LIMIT));
            for (i, row) in rows.iter().enumerate() {
                assert_eq!(*row, json!([i]));
            }
            assert!(!truncated, "overflow is the read-loop stop signal");
            if size == MCP_SESSION_ROW_LIMIT {
                assert!(!consume_result_chunk(
                    chunk(
                        Some(json!({"kind":"statementMetadata","truncated":true})),
                        Value::Null,
                        vec![]
                    ),
                    &mut columns,
                    &mut rows,
                    &mut truncated,
                ));
                assert!(
                    truncated,
                    "an exactly full result still reads later metadata"
                );
                assert!(consume_result_chunk(
                    chunk(None, Value::Null, vec![json!(["excess"])]),
                    &mut columns,
                    &mut rows,
                    &mut truncated,
                ));
                assert_eq!(rows.len(), MCP_SESSION_ROW_LIMIT);
            }
        }
    }
}

#[test]
fn preserves_payload_precedence_null_fallback_and_untyped_metadata() {
    let mut columns = Value::Null;
    let mut rows = Vec::new();
    let mut truncated = false;
    for page in [
        chunk(
            Some(json!({"kind":"rows","columns":"invalid","rows":{"not":"array"}})),
            json!(["typed-ignored"]),
            vec![json!(["typed-ignored"])],
        ),
        chunk(
            Some(json!({"kind":"statementColumns","truncated":"true"})),
            json!(["typed-ignored"]),
            vec![json!(["typed-ignored"])],
        ),
        chunk(
            Some(json!({"kind":"statementMetadata","columns":{"opaque":true},"truncated":true})),
            json!(["typed-ignored"]),
            vec![json!(["typed-ignored"])],
        ),
        chunk(
            Some(json!({"kind":"unknown"})),
            json!(["later"]),
            vec![json!([null, 9223372036854775807_i64])],
        ),
        chunk(
            Some(json!({"kind":"rows","columns":["later"],"rows":[["字"]]})),
            json!(["typed-ignored"]),
            vec![json!(["typed-ignored"])],
        ),
    ] {
        assert!(!consume_result_chunk(
            page,
            &mut columns,
            &mut rows,
            &mut truncated
        ));
    }
    assert_eq!(columns, json!({"opaque":true}));
    assert_eq!(
        rows,
        vec![json!([null, 9223372036854775807_i64]), json!(["字"])]
    );
    assert!(truncated);
}

#[test]
fn consumes_original_owned_buffers_from_both_publication_shapes() {
    for explicit in [false, true] {
        let value = json!([["字".repeat(2048)]]);
        let column = json!(["column".repeat(256)]);
        let row_ptr = value[0][0].as_str().unwrap().as_ptr();
        let col_ptr = column[0].as_str().unwrap().as_ptr();
        let page = if explicit {
            let mut output = json!({"kind":"rows"});
            output["rows"] = value;
            output["columns"] = column;
            chunk(Some(output), Value::Null, vec![])
        } else {
            chunk(
                None,
                column,
                match value {
                    Value::Array(rows) => rows,
                    _ => unreachable!(),
                },
            )
        };
        let mut columns = Value::Null;
        let mut rows = Vec::new();
        let mut truncated = false;
        assert!(!consume_result_chunk(
            page,
            &mut columns,
            &mut rows,
            &mut truncated
        ));
        assert_eq!(rows[0][0].as_str().unwrap().as_ptr(), row_ptr);
        assert_eq!(columns[0].as_str().unwrap().as_ptr(), col_ptr);
    }
}
