
use crate::components::history::history_entry_card::HistoryEntryVm;
use crate::components::history::history_filter_bar::{
    HistoryQueryState, HistoryRange, HistorySort, HistoryStatus,
};
use crate::support::formatters::iso_from_epoch_millis;
use std::fmt::Write;

fn range_days(range: HistoryRange) -> Option<i64> {
    match range {
        HistoryRange::All => None,
        HistoryRange::Today => Some(1),
        HistoryRange::D7 => Some(7),
        HistoryRange::D30 => Some(30),
        HistoryRange::D90 => Some(90),
    }
}

pub fn range_since_iso(range: HistoryRange, now_ms: i64) -> Option<String> {
    range_days(range).map(|days| iso_from_epoch_millis(now_ms - days * 86_400_000))
}

pub fn build_history_args(state: &HistoryQueryState, limit: i64, now_ms: i64) -> serde_json::Value {
    let search = state.search.trim();
    let database = state.database.trim();
    let schema = state.schema.trim();
    serde_json::json!({
        "limit": limit,
        "connectionId": if state.connection_id == "all" { None } else { Some(&state.connection_id) },
        "database": if database.is_empty() { None } else { Some(database) },
        "schema": if schema.is_empty() { None } else { Some(schema) },
        "search": if search.is_empty() { None } else { Some(search) },
        "since": range_since_iso(state.range, now_ms),
        "order": state.sort.as_value(),
    })
}

pub fn apply_status_filter<'a, T>(
    entries: &'a [T],
    status: HistoryStatus,
    success_of: impl Fn(&T) -> bool,
) -> Vec<&'a T> {
    entries
        .iter()
        .filter(|e| status_matches(status, || success_of(e)))
        .collect()
}

pub(crate) fn status_matches(status: HistoryStatus, success: impl FnOnce() -> bool) -> bool {
    match status {
        HistoryStatus::Success => success(),
        HistoryStatus::Failed => !success(),
        HistoryStatus::All => true,
    }
}

pub fn is_truncated(entries_len: usize, total: usize) -> bool {
    total > entries_len
}

pub fn truncation_notice(entries_len: usize, total: usize) -> Option<(usize, usize)> {
    is_truncated(entries_len, total).then_some((entries_len, total))
}

pub fn build_sql_export(entries: &[HistoryEntryVm], connection_name: Option<&str>) -> String {
    build_sql_export_from_rows(entries, connection_name).1
}

pub(crate) fn build_sql_export_from_rows<'a>(
    entries: impl IntoIterator<Item = &'a HistoryEntryVm>,
    connection_name: Option<&str>,
) -> (usize, String) {
    let mut output = String::new();
    let mut count = 0;
    for row in entries {
        let e = &row.record;
        if count != 0 {
            output.push('\n');
        } else if let Some(name) = connection_name {
            let _ = writeln!(output, "-- {name}");
        }
        count += 1;
        let status = if e.success { "ok" } else { "FAILED" };
        let database = e
            .database
            .as_deref()
            .filter(|d| !d.is_empty())
            .unwrap_or("default");
        let _ = write!(
            output,
            "-- {} · {} · {}ms · {}",
            e.executed_at, database, row.execution_time_ms, status
        );
        if let Some(rows) = row.rows_affected {
            let _ = write!(output, ", {rows} rows");
        }
        output.push('\n');
        let sql = e.sql.trim_end();
        output.push_str(sql);
        if !sql.ends_with(';') {
            output.push(';');
        }
        output.push('\n');
    }
    (count, output)
}

pub fn export_file_name(count: usize) -> String {
    if count == 1 {
        "query.sql".to_owned()
    } else {
        format!("queries-{count}.sql")
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn entry(sql: &str) -> HistoryEntryVm {
        HistoryEntryVm {
            connection_id: "fixture".into(),
            record: datazen_ui_api::QueryHistoryRecord {
                id: "h1".to_owned(),
                success: true,
                database: Some("app".to_owned()),
                executed_at: "2026-01-01T00:00:00Z".to_owned(),
                sql: sql.to_owned(),
                error_message: None,
            },
            schema: None,
            execution_time_ms: 12,
            rows_affected: Some(3),
        }
    }

    const NOW_MS: i64 = 1_781_524_800_000;

    #[test]
    fn range_steps_back_the_right_number_of_days() {
        assert_eq!(range_since_iso(HistoryRange::All, NOW_MS), None);
        assert_eq!(
            range_since_iso(HistoryRange::Today, NOW_MS).as_deref(),
            Some("2026-06-14T12:00:00.000Z")
        );
        assert_eq!(
            range_since_iso(HistoryRange::D7, NOW_MS).as_deref(),
            Some("2026-06-08T12:00:00.000Z")
        );
        assert_eq!(
            range_since_iso(HistoryRange::D30, NOW_MS).as_deref(),
            Some("2026-05-16T12:00:00.000Z")
        );
        assert_eq!(
            range_since_iso(HistoryRange::D90, NOW_MS).as_deref(),
            Some("2026-03-17T12:00:00.000Z")
        );
    }

    #[test]
    fn args_drop_sentinels_and_blanks() {
        let args = build_history_args(&HistoryQueryState::default(), 200, NOW_MS);
        assert_eq!(
            args,
            serde_json::json!({
                "limit": 200,
                "connectionId": null,
                "database": null,
                "schema": null,
                "search": null,
                "since": null,
                "order": "recent",
            })
        );
    }

    #[test]
    fn args_pass_choices_through_and_trim() {
        let state = HistoryQueryState {
            connection_id: "c9".to_owned(),
            database: "  sales ".to_owned(),
            schema: "public".to_owned(),
            search: "  users  ".to_owned(),
            range: HistoryRange::D7,
            sort: HistorySort::Slowest,
            ..HistoryQueryState::default()
        };
        let args = build_history_args(&state, 50, NOW_MS);
        assert_eq!(args["connectionId"], serde_json::json!("c9"));
        assert_eq!(args["database"], serde_json::json!("sales"));
        assert_eq!(args["schema"], serde_json::json!("public"));
        assert_eq!(args["search"], serde_json::json!("users"));
        assert_eq!(args["limit"], serde_json::json!(50));
        assert_eq!(args["order"], serde_json::json!("slowest"));
        assert_eq!(args["since"], serde_json::json!("2026-06-08T12:00:00.000Z"));
        let blank = HistoryQueryState {
            search: "   ".to_owned(),
            ..HistoryQueryState::default()
        };
        assert_eq!(
            build_history_args(&blank, 10, NOW_MS)["search"],
            serde_json::json!(null)
        );
    }

    #[test]
    fn status_filter_keeps_successes_failures_or_everything() {
        let rows = vec![
            entry("a"),
            {
                let mut row = entry("b");
                row.record.success = false;
                row
            },
            entry("c"),
        ];
        assert_eq!(
            apply_status_filter(&rows, HistoryStatus::All, |e| e.record.success).len(),
            3
        );
        let success_sql: Vec<&str> =
            apply_status_filter(&rows, HistoryStatus::Success, |e| e.record.success)
                .iter()
                .map(|e| e.record.sql.as_str())
                .collect();
        assert_eq!(success_sql, vec!["a", "c"]);
        let failed: Vec<&str> =
            apply_status_filter(&rows, HistoryStatus::Failed, |e| e.record.success)
                .iter()
                .map(|e| e.record.sql.as_str())
                .collect();
        assert_eq!(failed, vec!["b"]);
    }

    #[test]
    fn truncation_reports_the_honest_counts() {
        assert!(!is_truncated(1, 1));
        assert_eq!(truncation_notice(1, 1), None);
        assert!(is_truncated(1, 57));
        assert_eq!(truncation_notice(1, 57), Some((1, 57)));
        assert!(!is_truncated(0, 0));
        assert_eq!(truncation_notice(0, 0), None);
    }

    #[test]
    fn sql_export_terminates_annotates_and_preserves_order() {
        assert_eq!(build_sql_export(&[], None), "");
        let rows = vec![
            {
                let mut row = entry("SELECT 1");
                row.record.executed_at = "2026-01-02T00:00:00Z".to_owned();
                row
            },
            {
                let mut row = entry("SELECT 2");
                row.record.executed_at = "2026-01-01T00:00:00Z".to_owned();
                row
            },
        ];
        let sql = build_sql_export(&rows, Some("local-pg"));
        let lines: Vec<&str> = sql.split('\n').collect();
        assert_eq!(lines[0], "-- local-pg");
        assert!(sql.find("SELECT 1").unwrap_or(0) < sql.find("SELECT 2").unwrap_or(0));
        assert!(sql.contains("SELECT 1;"));
        assert!(sql.contains("2026-01-02"));
        assert!(build_sql_export(&[entry("SELECT 1;")], None).contains("SELECT 1;\n"));
        assert!(build_sql_export(&[entry("SELECT 1")], None).contains("SELECT 1;\n"));
        assert!(!build_sql_export(&[entry("SELECT 1;   ")], None).contains("SELECT 1;;"));
        assert!(build_sql_export(&[entry("SELECT 1 ;")], None).contains("SELECT 1 ;"));
        let mut failed = entry("SELECT bad");
        failed.record.success = false;
        assert!(build_sql_export(&[failed], None).contains("FAILED"));
        let mut no_db = entry("SELECT 1");
        no_db.record.database = Some(String::new());
        assert!(build_sql_export(&[no_db], None).contains("default"));
        assert!(build_sql_export(&[entry("SELECT 1")], None).starts_with("-- 2026-01-01"));
    }

    #[test]
    fn file_names_are_singular_or_counted() {
        assert_eq!(export_file_name(1), "query.sql");
        assert_eq!(export_file_name(4), "queries-4.sql");
    }
}
