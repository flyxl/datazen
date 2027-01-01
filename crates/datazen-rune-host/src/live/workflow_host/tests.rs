use super::*;
use datazen_driver_api::ConnectionHandle;

#[test]
fn workflow_dialect_follows_only_the_open_connection() {
    for factory in datazen_driver_bundle::factories() {
        let driver = factory.create();
        let expected = driver
            .sql_literal_dialect()
            .map(SqlTemplateDialect::from)
            .unwrap_or_default();
        let live = Mutex::new(LiveSession {
            driver: Some(driver),
            connection: Some("active".into()),
            handle: Some(ConnectionHandle {
                id: "test".into(),
                pool_id: "pool".into(),
            }),
            ..LiveSession::default()
        });
        assert_eq!(template_dialect(&live, "active"), expected);
        assert_eq!(
            template_dialect(&live, "other"),
            SqlTemplateDialect::default()
        );
        live.lock().unwrap().handle = None;
        assert_eq!(
            template_dialect(&live, "active"),
            SqlTemplateDialect::default()
        );
    }
}

#[test]
fn workflow_reports_preserve_the_row_limit_and_step_time() {
    for limit in [0, 1, 2, 3] {
        let result = QueryResult {
            columns: vec![],
            rows: vec![vec![None], vec![None]],
            rows_affected: Some(2),
            execution_time_ms: 42,
        };
        let report = query_result("SELECT 1", result, limit).unwrap();
        let report: MultiQueryResult = serde_json::from_value(report.data).unwrap();
        assert_eq!(report.total_time_ms, 0);
        assert_eq!(report.results.len(), 1);
        let statement = &report.results[0];
        assert_eq!(statement.sql, "SELECT 1");
        assert_eq!(statement.rows.len(), limit.min(2));
        assert_eq!(statement.truncated, limit < 2);
        assert_eq!(statement.execution_time_ms, 42);
        assert_eq!(statement.rows_affected, Some(2));
    }
}
