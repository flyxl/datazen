
use crate::components::history::history_entry_card::HistoryEntryVm;
use crate::components::history::history_filter_bar::{
    HistoryQueryState, HistoryRange, HistorySort, HistoryStatus,
};
use datazen_ui_api::{GlobalQueryHistoryOrder, GlobalQueryHistoryRequest};
use std::fmt::Write;

pub(crate) fn build_history_request(query: &HistoryQueryState) -> GlobalQueryHistoryRequest {
    let optional = |text: &str| {
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_owned())
    };
    GlobalQueryHistoryRequest {
        connection_id: (query.connection_id != "all").then(|| query.connection_id.clone()),
        database: optional(&query.database),
        schema: optional(&query.schema),
        search: query.search.clone(),
        range_days: match query.range {
            HistoryRange::All => None,
            HistoryRange::Today => Some(1),
            HistoryRange::D7 => Some(7),
            HistoryRange::D30 => Some(30),
            HistoryRange::D90 => Some(90),
        },
        order: match query.sort {
            HistorySort::Recent => GlobalQueryHistoryOrder::Recent,
            HistorySort::Oldest => GlobalQueryHistoryOrder::Oldest,
            HistorySort::Slowest => GlobalQueryHistoryOrder::Slowest,
        },
    }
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
    use crate::components::history::global_query_history_dialog::visible_rows;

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

    #[test]
    fn range_steps_back_the_right_number_of_days() {
        for (range, expected) in [
            (HistoryRange::All, None),
            (HistoryRange::Today, Some(1)),
            (HistoryRange::D7, Some(7)),
            (HistoryRange::D30, Some(30)),
            (HistoryRange::D90, Some(90)),
        ] {
            let query = HistoryQueryState { range, ..Default::default() };
            assert_eq!(build_history_request(&query).range_days, expected);
        }
    }

    #[test]
    fn args_drop_sentinels_and_blanks() {
        assert_eq!(
            build_history_request(&HistoryQueryState::default()),
            GlobalQueryHistoryRequest {
                connection_id: None,
                database: None,
                schema: None,
                search: String::new(),
                range_days: None,
                order: GlobalQueryHistoryOrder::Recent,
            },
        );
    }

    #[test]
    fn args_pass_choices_through_and_trim() {
        let state = HistoryQueryState {
            connection_id: "c9".to_owned(),
            database: "  sales ".to_owned(),
            schema: " public ".to_owned(),
            search: "  users  ".to_owned(),
            range: HistoryRange::D7,
            sort: HistorySort::Slowest,
            ..HistoryQueryState::default()
        };
        let request = build_history_request(&state);
        assert_eq!(request.connection_id.as_deref(), Some("c9"));
        assert_eq!(request.database.as_deref(), Some("sales"));
        assert_eq!(request.schema.as_deref(), Some("public"));
        assert_eq!(request.search, "  users  ");
        assert_eq!(request.order, GlobalQueryHistoryOrder::Slowest);
        assert_eq!(request.range_days, Some(7));
        let blank = HistoryQueryState {
            database: "   ".to_owned(),
            schema: "  ".to_owned(),
            search: "   ".to_owned(),
            sort: HistorySort::Oldest,
            ..HistoryQueryState::default()
        };
        let request = build_history_request(&blank);
        assert_eq!(request.database, None);
        assert_eq!(request.schema, None);
        assert_eq!(request.search, "   ");
        assert_eq!(request.order, GlobalQueryHistoryOrder::Oldest);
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
            visible_rows(&rows, HistoryStatus::All).count(),
            3
        );
        let success_sql: Vec<&str> =
            visible_rows(&rows, HistoryStatus::Success)
                .map(|e| e.record.sql.as_str())
                .collect();
        assert_eq!(success_sql, vec!["a", "c"]);
        let failed: Vec<&str> =
            visible_rows(&rows, HistoryStatus::Failed)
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
        assert_eq!(build_sql_export_from_rows(&[], None), (0, String::new()));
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
        let (count, sql) = build_sql_export_from_rows(&rows, Some("local-pg"));
        assert_eq!(count, 2);
        let lines: Vec<&str> = sql.split('\n').collect();
        assert_eq!(lines[0], "-- local-pg");
        assert!(sql.find("SELECT 1").unwrap_or(0) < sql.find("SELECT 2").unwrap_or(0));
        assert!(sql.contains("SELECT 1;"));
        assert!(sql.contains("2026-01-02"));
        assert!(build_sql_export_from_rows(&[entry("SELECT 1;")], None).1.contains("SELECT 1;\n"));
        assert!(build_sql_export_from_rows(&[entry("SELECT 1")], None).1.contains("SELECT 1;\n"));
        assert!(!build_sql_export_from_rows(&[entry("SELECT 1;   ")], None).1.contains("SELECT 1;;"));
        assert!(build_sql_export_from_rows(&[entry("SELECT 1 ;")], None).1.contains("SELECT 1 ;"));
        let mut failed = entry("SELECT bad");
        failed.record.success = false;
        assert!(build_sql_export_from_rows(&[failed], None).1.contains("FAILED"));
        let mut no_db = entry("SELECT 1");
        no_db.record.database = Some(String::new());
        assert!(build_sql_export_from_rows(&[no_db], None).1.contains("default"));
        assert!(build_sql_export_from_rows(&[entry("SELECT 1")], None).1.starts_with("-- 2026-01-01"));
    }

    #[test]
    fn file_names_are_singular_or_counted() {
        assert_eq!(export_file_name(1), "query.sql");
        assert_eq!(export_file_name(4), "queries-4.sql");
    }
}
