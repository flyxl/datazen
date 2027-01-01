use super::*;

#[tokio::test]
async fn requires_an_active_provider_and_does_not_start_when_cancelled() {
    let home = tempfile::tempdir().expect("test directory");
    let cancelled = CancellationToken::new();
    assert_eq!(
        explain(home.path(), Summary::default(), cancelled.clone()).await,
        Err(Error::NotConfigured)
    );
    cancelled.cancel();
    assert_eq!(
        explain(home.path(), Summary::default(), cancelled).await,
        Err(Error::Failed)
    );
}

#[test]
fn model_request_only_contains_the_aggregate_report() {
    let report = Summary {
        inserts: 2,
        updates: 3,
        deletes: 5,
        unchanged_tables: 7,
        language: BuiltinLanguage::SimplifiedChinese,
    };
    let request = request("fixture-model".into(), report, CancellationToken::new());
    assert!(request.tools.is_none() && request.previous_response_id.is_none());
    assert_eq!(request.messages.len(), 1);
    assert!(request.messages[0].content.contains("Simplified Chinese"));
    assert!(request.messages[0]
        .content
        .ends_with("Inserts: 2\nUpdates: 3\nDeletes: 5\nUnchanged tables: 7"));
}
