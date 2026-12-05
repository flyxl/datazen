//! Read-only toolbar history search over a single connection-scoped cache snapshot.
use std::{cmp::Ordering, collections::BTreeMap};
use datazen_ui_api::{QueryHistoryRecord, ToolbarQueryHistoryEntry};
use super::{history_database_label, FileQueryHistory, HistoryError, QueryHistoryEntry, KEEP};

pub(crate) const MAX_SEARCH_BYTES: usize = 512;
const PAGE_CAP: usize = 50;
const MAX_INVENTORY_LABEL_BYTES: usize = 256 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ToolbarHistoryScope { Current, All }

pub(crate) struct ToolbarHistorySearch<'a> {
    pub(crate) connection_id: &'a str,
    pub(crate) scope: ToolbarHistoryScope,
    pub(crate) selected_database: Option<&'a str>,
    pub(crate) search: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum EffectiveToolbarScope { Current(String), All, AllBecauseCurrentAbsent }

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ToolbarHistoryGroup {
    /// None is the existing unknown bucket; raw labels are not an alternate identity.
    pub(crate) database: Option<String>,
    pub(crate) total: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ToolbarHistoryPage {
    pub(crate) scope: EffectiveToolbarScope,
    /// Unfiltered inventory of the requested connection, newest group first.
    pub(crate) groups: Vec<ToolbarHistoryGroup>,
    pub(crate) connection_total: u64,
    /// Matches in the effective scope before limiting the page.
    pub(crate) matched_total: u64,
    pub(crate) entries: Vec<ToolbarQueryHistoryEntry>,
}

impl FileQueryHistory {
    pub(crate) fn toolbar_history_page(
        &self, request: &ToolbarHistorySearch<'_>,
    ) -> Result<ToolbarHistoryPage, HistoryError> {
        #[cfg(target_os = "linux")]
        self.require_started()?;
        let needle = normalized_search(request)?;
        let rows = self.state.lock()
            .map_err(|_| HistoryError::new("Could not read query history."))?;
        read_page(&rows, request, &needle)
    }
}

fn normalized_search(request: &ToolbarHistorySearch<'_>) -> Result<String, HistoryError> {
    // Reject oversized/unexpected input; never report matches for a truncated query.
    if request.connection_id.is_empty()
        || request.search.len() > MAX_SEARCH_BYTES
        || request.search.chars().any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
    {
        return Err(HistoryError::new("Invalid toolbar history search."));
    }
    Ok(request.search.trim().to_lowercase())
}

fn contains_sql(sql: &str, lowered: &str) -> bool {
    if lowered.is_empty() { return true; }
    if sql.is_ascii() && lowered.is_ascii() {
        return sql.as_bytes().windows(lowered.len())
            .any(|part| part.eq_ignore_ascii_case(lowered.as_bytes()));
    }
    // Exactly the toolbar's Unicode lowering, with at most one row's
    // temporary folded SQL held at a time.
    sql.to_lowercase().contains(lowered)
}

fn chronology(left: &QueryHistoryEntry, right: &QueryHistoryEntry) -> Ordering {
    left.executed_at.cmp(&right.executed_at).then_with(|| left.id.cmp(&right.id))
}

fn read_page(
    entries: &[QueryHistoryEntry], request: &ToolbarHistorySearch<'_>, needle: &str,
) -> Result<ToolbarHistoryPage, HistoryError> {
    let connection = || entries.iter().filter(|entry| entry.connection_id == request.connection_id);
    let mut groups: BTreeMap<Option<&str>, (u64, &QueryHistoryEntry)> = BTreeMap::new();
    let mut inventory_bytes = 0usize;
    let mut connection_total = 0;
    for entry in connection() {
        let key = history_database_label(&entry.database);
        if groups.len() >= KEEP && !groups.contains_key(&key) {
            return Err(HistoryError::new("Toolbar query history inventory is too large."));
        }
        let (count, newest) = groups.entry(key).or_insert_with(|| {
            inventory_bytes = inventory_bytes.saturating_add(key.map_or(0, str::len));
            (0, entry)
        });
        if inventory_bytes > MAX_INVENTORY_LABEL_BYTES {
            return Err(HistoryError::new("Toolbar query history inventory is too large."));
        }
        *count += 1;
        if chronology(entry, newest).is_gt() { *newest = entry; }
        connection_total += 1;
    }

    // Existence is decided before SQL filtering: an existing current
    // database with no matches is not an All fallback.
    let current = request.selected_database.and_then(history_database_label)
        .filter(|name| groups.contains_key(&Some(*name)));
    let scope = match (request.scope, current) {
        (ToolbarHistoryScope::Current, Some(name)) => EffectiveToolbarScope::Current(name.to_owned()),
        (ToolbarHistoryScope::Current, None) => EffectiveToolbarScope::AllBecauseCurrentAbsent,
        (ToolbarHistoryScope::All, _) => EffectiveToolbarScope::All,
    };
    let effective_database = match &scope {
        EffectiveToolbarScope::Current(name) => Some(name.as_str()),
        _ => None,
    };
    let mut matched: Vec<_> = connection()
        .filter(|entry| effective_database
            .is_none_or(|database| history_database_label(&entry.database) == Some(database)))
        .filter(|entry| contains_sql(&entry.sql, needle))
        .collect();
    let matched_total = matched.len() as u64;
    matched.sort_by(|a, b| chronology(b, a));

    let mut inventory: Vec<_> = groups.into_iter().collect();
    inventory.sort_by(|(key_a, (_, latest_a)), (key_b, (_, latest_b))| {
        chronology(latest_b, latest_a).then_with(|| key_a.cmp(key_b))
    });
    let groups = inventory.into_iter().map(|(name, (total, _))| ToolbarHistoryGroup {
        database: name.map(str::to_owned),
        total,
    }).collect();

    Ok(ToolbarHistoryPage {
        scope, groups, connection_total, matched_total,
        entries: matched.into_iter().take(PAGE_CAP).map(|entry| ToolbarQueryHistoryEntry {
            record: QueryHistoryRecord {
                id: entry.id.clone(),
                database: history_database_label(&entry.database).map(str::to_owned),
                executed_at: entry.executed_at.to_rfc3339(),
                sql: entry.sql.clone(),
                success: entry.success,
                // Keep the existing selected-row error affordance. Its text
                // does not participate in SQL search or group inventory.
                error_message: entry.error_message.clone(),
            },
            execution_time_ms: entry.execution_time_ms,
            rows_affected: entry.rows_affected,
        }).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::DateTime;

    fn entry(id: impl Into<String>, time: i64, conn: &str, db: &str, sql: &str) -> QueryHistoryEntry {
        QueryHistoryEntry {
            id: id.into(), connection_id: conn.into(), database: db.into(), schema: None,
            sql: sql.into(), executed_at: DateTime::from_timestamp(time, 0).unwrap(),
            execution_time_ms: 0, rows_affected: Some(0), success: true, error_message: None,
        }
    }

    fn search(data: &[QueryHistoryEntry], scope: ToolbarHistoryScope, db: Option<&str>, text: &str)
        -> ToolbarHistoryPage
    {
        let request = ToolbarHistorySearch { connection_id: "ours", scope, selected_database: db, search: text };
        read_page(data, &request, &normalized_search(&request).unwrap()).unwrap()
    }

    #[test]
    fn finds_older_unicode_sql_without_other_connections_or_current_database_fallback() {
        use ToolbarHistoryScope::*;
        let mut data = vec![entry("older", 50, "ours", " other ", "SELECT 'Ärger 中文'")];
        for i in 0..60 {
            data.push(entry(format!("recent-{i}"), 100 + i, "ours", " main ", "SELECT nothing"));
        }
        data.push(entry("alien", 900, "theirs", "missing", "SELECT 'Ärger 中文'"));
        data.push(entry("bad-label", 200, "ours", "/private/db.sqlite", "SELECT unrelated"));

        let current = search(&data, Current, Some("main"), " ÄRGER 中文 ");
        assert_eq!(current.scope, EffectiveToolbarScope::Current("main".into()));
        assert_eq!(current.connection_total, 62);
        assert_eq!(current.matched_total, 0);
        assert!(current.entries.is_empty());
        assert_eq!(current.groups, vec![
            ToolbarHistoryGroup { database: None, total: 1 },
            ToolbarHistoryGroup { database: Some("main".into()), total: 60 },
            ToolbarHistoryGroup { database: Some("other".into()), total: 1 },
        ]);

        let all = search(&data, All, Some("main"), " ärger 中文 ");
        assert_eq!(all.scope, EffectiveToolbarScope::All);
        assert_eq!(all.matched_total, 1);
        assert_eq!(all.entries[0].record.id, "older");
        assert_eq!(all.entries[0].rows_affected, Some(0));

        let fallback = search(&data, Current, Some("missing"), " ÄRGER 中文 ");
        assert_eq!(fallback.scope, EffectiveToolbarScope::AllBecauseCurrentAbsent);
        assert_eq!(fallback.entries, all.entries);
        assert_eq!(fallback.groups, current.groups);
    }

    #[test]
    fn complete_match_count_but_only_fifty_newest_rows_with_stable_id_ties() {
        let data: Vec<_> = (0..70).rev()
            .map(|i| entry(format!("{i:03}"), i / 5, "ours", "main", "SELECT Anything"))
            .collect();
        let page = search(&data, ToolbarHistoryScope::All, None, "anything");
        assert_eq!((page.connection_total, page.matched_total, page.entries.len()), (70, 70, 50));
        assert_eq!(page.entries.first().unwrap().record.id, "069");
        assert_eq!(page.entries.last().unwrap().record.id, "020");
    }

    #[test]
    fn rejects_oversized_search_or_inventory_without_reclassifying_logical_names() {
        let request = |search| ToolbarHistorySearch {
            connection_id: "ours", scope: ToolbarHistoryScope::All, selected_database: None, search,
        };
        assert_eq!(normalized_search(&request(" \t\n ")).unwrap(), "");
        assert!(normalized_search(&request("\u{0000}")).is_err());
        let oversized = "é".repeat(MAX_SEARCH_BYTES / 2 + 1);
        assert!(normalized_search(&request(&oversized)).is_err());
        let data = [entry("too-large", 0, "ours", &"z".repeat(MAX_INVENTORY_LABEL_BYTES + 1), "SELECT 1")];
        assert!(read_page(&data, &request(""), "").is_err());
        let data = [entry("logical", 0, "ours", "logical/name", "SELECT 1")];
        assert_eq!(
            search(&data, ToolbarHistoryScope::Current, Some("logical/name"), "").scope,
            EffectiveToolbarScope::Current("logical/name".into()),
        );
    }
}
