use super::*;
use chrono::DateTime;

fn entry(
    id: impl Into<String>,
    time: i64,
    conn: &str,
    db: &str,
    sql: &str,
) -> QueryHistoryEntry {
    QueryHistoryEntry {
        id: id.into(),
        connection_id: conn.into(),
        database: db.into(),
        schema: None,
        sql: sql.into(),
        executed_at: DateTime::from_timestamp(time, 0).unwrap(),
        execution_time_ms: 0,
        rows_affected: Some(0),
        success: true,
        error_message: None,
    }
}

fn search(
    data: &[QueryHistoryEntry],
    scope: ToolbarHistoryScope,
    db: Option<&str>,
    text: &str,
) -> ToolbarHistoryPage {
    let request = ToolbarHistorySearch {
        connection_id: "ours",
        scope,
        selected_database: db,
        search: text,
    };
    read_page(data, &request, &normalized_search(&request).unwrap()).unwrap()
}

#[test]
fn finds_older_unicode_sql_without_other_connections_or_current_database_fallback() {
    use ToolbarHistoryScope::*;
    let mut data = vec![entry("older", 50, "ours", " other ", "SELECT 'Ärger 中文'")];
    for i in 0..60 {
        data.push(entry(
            format!("recent-{i}"),
            100 + i,
            "ours",
            " main ",
            "SELECT nothing",
        ));
    }
    data.push(entry(
        "alien",
        900,
        "theirs",
        "missing",
        "SELECT 'Ärger 中文'",
    ));
    data.push(entry(
        "bad-label",
        200,
        "ours",
        "/private/db.sqlite",
        "SELECT unrelated",
    ));

    let current = search(&data, Current, Some("main"), " ÄRGER 中文 ");
    assert_eq!(
        current.effective_scope,
        EffectiveToolbarScope::Current("main".into())
    );
    assert_eq!(current.connection_total, 62);
    assert_eq!(current.matched_total, 0);
    assert!(current.entries.is_empty());
    assert_eq!(
        current.groups,
        vec![
            ToolbarHistoryGroup {
                database: None,
                total: 1
            },
            ToolbarHistoryGroup {
                database: Some("main".into()),
                total: 60
            },
            ToolbarHistoryGroup {
                database: Some("other".into()),
                total: 1
            },
        ]
    );

    let all = search(&data, All, Some("main"), " ärger 中文 ");
    assert_eq!(all.effective_scope, EffectiveToolbarScope::All);
    assert_eq!(all.matched_total, 1);
    assert_eq!(all.entries[0].record.id, "older");
    assert_eq!(all.entries[0].rows_affected, Some(0));

    let fallback = search(&data, Current, Some("missing"), " ÄRGER 中文 ");
    assert_eq!(
        fallback.effective_scope,
        EffectiveToolbarScope::AllBecauseCurrentAbsent
    );
    assert_eq!(fallback.entries, all.entries);
    assert_eq!(fallback.groups, current.groups);
}

#[test]
fn complete_match_count_but_only_fifty_newest_rows_with_stable_id_ties() {
    let data: Vec<_> = (0..70)
        .rev()
        .map(|i| entry(format!("{i:03}"), i / 5, "ours", "main", "SELECT Anything"))
        .collect();
    let page = search(&data, ToolbarHistoryScope::All, None, "anything");
    assert_eq!(
        (
            page.connection_total,
            page.matched_total,
            page.entries.len()
        ),
        (70, 70, 50)
    );
    assert_eq!(page.entries.first().unwrap().record.id, "069");
    assert_eq!(page.entries.last().unwrap().record.id, "020");
}

#[test]
fn rejects_oversized_search_or_inventory_without_reclassifying_logical_names() {
    let request = |search| ToolbarHistorySearch {
        connection_id: "ours",
        scope: ToolbarHistoryScope::All,
        selected_database: None,
        search,
    };
    assert_eq!(normalized_search(&request(" \t\n ")).unwrap(), "");
    assert_eq!(
        normalized_search(&request("\u{0000}")),
        Err(Error::InvalidSearch)
    );
    let oversized = "é".repeat(MAX_SEARCH_BYTES / 2 + 1);
    assert_eq!(
        normalized_search(&request(&oversized)),
        Err(Error::InvalidSearch)
    );
    let data = [entry(
        "too-large",
        0,
        "ours",
        &"z".repeat(MAX_INVENTORY_LABEL_BYTES + 1),
        "SELECT 1",
    )];
    assert_eq!(read_page(&data, &request(""), ""), Err(Error::Unavailable));
    let data = [entry("logical", 0, "ours", "logical/name", "SELECT 1")];
    assert_eq!(
        search(
            &data,
            ToolbarHistoryScope::Current,
            Some("logical/name"),
            ""
        )
        .effective_scope,
        EffectiveToolbarScope::Current("logical/name".into()),
    );
}
