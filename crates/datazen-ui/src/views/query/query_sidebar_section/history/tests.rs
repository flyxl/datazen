use super::*;
use datazen_ui_api::{QueryHistoryRecord, ToolbarQueryHistoryGroup};

fn entry(id: &str, sql: &str, database: Option<&str>, at: &str) -> ToolbarQueryHistoryEntry {
    ToolbarQueryHistoryEntry {
        record: QueryHistoryRecord {
            id: id.into(),
            sql: sql.into(),
            database: database.map(str::to_owned),
            executed_at: at.into(),
            success: true,
            error_message: None,
        },
        execution_time_ms: 12,
        rows_affected: Some(3),
    }
}

fn ids<'a>(section: &HistorySection<'a>) -> Vec<&'a str> {
    section
        .items
        .iter()
        .map(|&(_, entry)| entry.record.id.as_str())
        .collect()
}

#[test]
fn grouping_buckets_blank_databases_and_lookup_uses_trimmed_exact_identity() {
    let rows = [
        entry(
            "known",
            "SELECT known",
            Some(" app "),
            "2026-01-02T00:00:00Z",
        ),
        entry("blank", "SELECT blank", Some("   "), "2026-01-03T00:00:00Z"),
        entry("none", "SELECT none", None, "2026-01-04T00:00:00Z"),
    ];
    let groups = group_history(&rows, "unrecorded");
    assert_eq!(groups.len(), 2);
    let unknown = find_group(&groups, Some(UNKNOWN_DB_KEY)).unwrap();
    assert_eq!(groups[unknown].label, Some("unrecorded"));
    assert_eq!(ids(&groups[unknown]), ["blank", "none"]);
    let app = find_group(&groups, Some(" app ")).unwrap();
    assert_eq!(groups[app].items[0].1.record.sql, "SELECT known");
    assert_eq!(groups[app].items[0].0, 0);
    assert!(std::ptr::eq(groups[app].items[0].1, &rows[0]));
    assert!(find_group(&groups, None).is_none());
    assert!(find_group(&groups, Some("  ")).is_none());
    assert!(find_group(&groups, Some("other")).is_none());
}

#[test]
fn legacy_scope_groups_fallback_and_search_keep_original_rows_and_order() {
    // Same real grouping obligations as the old T508 scene, now applied to
    // the typed records consumed by the mounted legacy adapter.
    let rows = [
        entry(
            "a1",
            "SELECT * FROM analytics_events",
            Some("analytics"),
            "2026-03-03T00:00:00Z",
        ),
        entry(
            "a2",
            "SELECT * FROM analytics_other",
            Some("analytics"),
            "2026-03-02T00:00:00Z",
        ),
        entry(
            "b1",
            "SELECT * FROM app_orders",
            Some("app"),
            "2026-03-01T00:00:00Z",
        ),
        entry(
            "b2",
            "UPDATE app_users SET name = 'x'",
            Some("app"),
            "2026-02-28T00:00:00Z",
        ),
        entry(
            "b3",
            "DELETE FROM app_cache",
            Some("app"),
            "2026-02-27T00:00:00Z",
        ),
    ];
    let (current, fallback) =
        legacy_sections(&rows, Some("app"), HistoryScope::Current, "", "Unknown");
    assert!(!fallback);
    assert_eq!(current.len(), 1);
    assert_eq!(current[0].label, None);
    assert_eq!(ids(&current[0]), ["b1", "b2", "b3"]);
    assert!(std::ptr::eq(current[0].items[0].1, &rows[2]));
    assert_eq!(current[0].items[0].0, 2);
    let (all, fallback) = legacy_sections(&rows, Some("app"), HistoryScope::All, "", "Unknown");
    assert!(!fallback);
    assert_eq!(
        (all[0].label, ids(&all[0])),
        (Some("analytics"), vec!["a1", "a2"])
    );
    assert_eq!(
        (all[1].label, ids(&all[1])),
        (Some("app"), vec!["b1", "b2", "b3"])
    );
    let (absent, fallback) = legacy_sections(
        &rows,
        Some("reporting"),
        HistoryScope::Current,
        "",
        "Unknown",
    );
    assert!(fallback);
    assert_eq!(absent[0].label, Some("analytics"));
    let (current, fallback) = legacy_sections(
        &rows,
        Some("app"),
        HistoryScope::Current,
        "  select * FROM ",
        "Unknown",
    );
    assert!(!fallback);
    assert_eq!(ids(&current[0]), ["b1"]);
    let (all, _) = legacy_sections(
        &rows,
        Some("app"),
        HistoryScope::All,
        "SELECT * FROM",
        "Unknown",
    );
    assert_eq!(ids(&all[0]), ["a1", "a2"]);
    assert_eq!(ids(&all[1]), ["b1"]);
    let (no_match, fallback) = legacy_sections(
        &rows,
        Some("app"),
        HistoryScope::Current,
        "no matching SQL",
        "Unknown",
    );
    assert!(
        !fallback,
        "existing current database must not fall back on a no-match"
    );
    assert_eq!(no_match.len(), 1);
    assert!(no_match[0].items.is_empty());
}

#[test]
fn unicode_matching_preserves_original_statement_and_scope() {
    let sql = "  SELECT 'Über-ΔΟΚΙΜΉ' AS Title;  ";
    let timestamp = "2026-01-02T00:00:00.5Z";
    let rows = [
        entry("other-match", sql, Some("archive"), timestamp),
        entry("main-match", sql, Some("main"), timestamp),
        entry(
            "main-decoy",
            "SELECT 'other Chinese history'",
            Some("main"),
            timestamp,
        ),
    ];
    let (current, _) = legacy_sections(
        &rows,
        Some("main"),
        HistoryScope::Current,
        "  ÜBER-δοκιμή  ",
        "Unknown",
    );
    assert_eq!(current.len(), 1);
    assert_eq!(ids(&current[0]), ["main-match"]);
    assert_eq!(current[0].items[0].1.record.sql, sql);
    assert!(std::ptr::eq(current[0].items[0].1, &rows[1]));
    let (all, _) = legacy_sections(
        &rows,
        Some("main"),
        HistoryScope::All,
        "  ÜBER-δοκιμή  ",
        "Unknown",
    );
    assert_eq!(all.len(), 2);
    assert_eq!(all.iter().flat_map(|s| &s.items).count(), 2);
    let (none, _) = legacy_sections(
        &rows,
        Some("main"),
        HistoryScope::All,
        "no matching SQL",
        "Unknown",
    );
    assert!(none.iter().all(|s| s.items.is_empty()));
}

#[test]
fn typed_worker_sections_keep_exact_host_order_membership_and_pointer_identity() {
    let page = ToolbarQueryHistorySearchPage {
        effective_scope: ToolbarQueryHistoryEffectiveScope::AllBecauseCurrentAbsent,
        // Worker scope is authoritative; newest-first group order need not be
        // inferred from the returned (possibly truncated) matching row dates.
        groups: vec![
            ToolbarQueryHistoryGroup {
                database: Some("a".into()),
                total: 30,
            },
            ToolbarQueryHistoryGroup {
                database: None,
                total: 2,
            },
        ],
        connection_total: 32,
        matched_total: 2,
        entries: vec![
            entry("u", "SELECT unknown", None, "2026-03-04T00:00:00Z"),
            entry("a", "SELECT exact", Some("a"), "2026-01-01T00:00:00Z"),
        ],
    };
    let sections = searched_sections(&page, "Unknown");
    assert_eq!(
        (sections[0].label, ids(&sections[0])),
        (Some("a"), vec!["a"])
    );
    assert_eq!(
        (sections[1].label, ids(&sections[1])),
        (Some("Unknown"), vec!["u"])
    );
    assert_eq!(sections[0].items[0].0, 1);
    assert!(std::ptr::eq(sections[0].items[0].1, &page.entries[1]));
    assert_eq!(sections[1].items[0].0, 0);
    assert!(std::ptr::eq(sections[1].items[0].1, &page.entries[0]));
    let current_page = ToolbarQueryHistorySearchPage {
        effective_scope: ToolbarQueryHistoryEffectiveScope::Current("a".into()),
        entries: vec![page.entries[1].clone()],
        ..page.clone()
    };
    let current = searched_sections(&current_page, "Unknown");
    assert_eq!(current[0].label, None);
    assert_eq!(ids(&current[0]), ["a"]);
}
