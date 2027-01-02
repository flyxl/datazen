use super::*;
use datazen_driver_api::resource::ResultSink as _;
use datazen_driver_api::Value;
use std::sync::Mutex;

#[tokio::test]
async fn owned_row_sink_preserves_tagged_wire_summary_and_block_limit() {
    let published = Arc::new(Mutex::new(Vec::new()));
    let observed = published.clone();
    let sink = Sink {
        id: rc::ExecutionId::new("fixture-execution"),
        publisher: Arc::new(move |id, output| {
            let observed = observed.clone();
            Box::pin(async move {
                assert_eq!(id.as_str(), "fixture-execution");
                observed.lock().unwrap().push(output);
                Ok(())
            })
        }),
    };
    let text = "owned Ω".repeat(128);
    let text_ptr = text.as_ptr();
    let chunk = dr::ResultChunk {
        statement_index: 2,
        sql: "SELECT fixture".into(),
        rows: vec![vec![
            Some(Value::String(text)),
            Some(Value::Timestamp("2027-01-01".into())),
            Some(Value::Integer(i64::MAX)),
            Some(Value::Float(-0.0)),
            Some(Value::Float(f64::NAN)),
            Some(Value::Bytes(vec![0, 255])),
            Some(Value::Json(serde_json::json!({"u64":u64::MAX}))),
            None,
        ]],
        rows_affected: None,
    };
    let old = serde_json::json!({"kind":"rows","statementIndex":chunk.statement_index,"sql":chunk.sql,"rows":chunk.rows,"rowsAffected":chunk.rows_affected});
    let old_bytes = serde_json::to_vec(&old).unwrap();
    sink.write(chunk).await.unwrap();
    {
        let observed = published.lock().unwrap();
        assert_eq!(observed.len(), 1);
        assert_eq!(serde_json::to_vec(&observed[0]).unwrap(), old_bytes);
        assert_eq!(
            observed[0]["rows"][0][0].as_str().unwrap().as_ptr(),
            text_ptr
        );
    }

    sink.write(dr::ResultChunk {
        statement_index: 2,
        sql: "SELECT fixture".into(),
        rows: Vec::new(),
        rows_affected: Some(5),
    })
    .await
    .unwrap();
    let rejected = sink
        .write(dr::ResultChunk {
            statement_index: 2,
            sql: "SELECT fixture".into(),
            rows: vec![vec![None]; 1025],
            rows_affected: None,
        })
        .await;
    assert!(
        matches!(rejected, Err(dr::ResourceError::SinkRejected { reason }) if reason == "driver result block row limit")
    );
    let observed = published.lock().unwrap();
    assert_eq!(observed.len(), 2);
    assert_eq!(
        observed[1],
        serde_json::json!({
            "kind":"statementSummary","statementIndex":2,"sql":"SELECT fixture","rowsAffected":5
        })
    );
}
