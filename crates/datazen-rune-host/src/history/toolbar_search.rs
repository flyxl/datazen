//! Read-only toolbar history search over a single connection-scoped cache snapshot.
use super::{history_database_label, FileQueryHistory, QueryHistoryEntry, KEEP};
use datazen_ui_api::{
    QueryHistoryRecord, ToolbarQueryHistoryEffectiveScope as EffectiveToolbarScope,
    ToolbarQueryHistoryEntry, ToolbarQueryHistoryGroup as ToolbarHistoryGroup,
    ToolbarQueryHistoryScope as ToolbarHistoryScope, ToolbarQueryHistorySearchError as Error,
    ToolbarQueryHistorySearchPage as ToolbarHistoryPage,
    TOOLBAR_QUERY_HISTORY_SEARCH_MAX_BYTES as MAX_SEARCH_BYTES,
};
use std::{cmp::Ordering, collections::BTreeMap};

const PAGE_CAP: usize = 50;
const MAX_INVENTORY_LABEL_BYTES: usize = 256 * 1024;

pub(crate) struct ToolbarHistorySearch<'a> {
    pub(crate) connection_id: &'a str,
    pub(crate) scope: ToolbarHistoryScope,
    pub(crate) selected_database: Option<&'a str>,
    pub(crate) search: &'a str,
}

impl FileQueryHistory {
    pub(crate) fn toolbar_history_page(
        &self,
        request: &ToolbarHistorySearch<'_>,
    ) -> Result<ToolbarHistoryPage, Error> {
        #[cfg(target_os = "linux")]
        self.require_started().map_err(|_| Error::Unavailable)?;
        let needle = normalized_search(request)?;
        let rows = self.state.lock().map_err(|_| Error::Unavailable)?;
        read_page(&rows, request, &needle)
    }
}

pub(crate) fn valid_search_input(connection_id: &str, search: &str) -> bool {
    !connection_id.is_empty()
        && search.len() <= MAX_SEARCH_BYTES
        && !search
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
}

fn normalized_search(request: &ToolbarHistorySearch<'_>) -> Result<String, Error> {
    // Reject oversized/unexpected input; never report matches for a truncated query.
    if !valid_search_input(request.connection_id, request.search) {
        return Err(Error::InvalidSearch);
    }
    Ok(request.search.trim().to_lowercase())
}

fn contains_sql(sql: &str, lowered: &str) -> bool {
    if lowered.is_empty() {
        return true;
    }
    if sql.is_ascii() && lowered.is_ascii() {
        return sql
            .as_bytes()
            .windows(lowered.len())
            .any(|part| part.eq_ignore_ascii_case(lowered.as_bytes()));
    }
    // Exactly the toolbar's Unicode lowering, with at most one row's
    // temporary folded SQL held at a time.
    sql.to_lowercase().contains(lowered)
}

fn chronology(left: &QueryHistoryEntry, right: &QueryHistoryEntry) -> Ordering {
    left.executed_at
        .cmp(&right.executed_at)
        .then_with(|| left.id.cmp(&right.id))
}

fn read_page(
    entries: &[QueryHistoryEntry],
    request: &ToolbarHistorySearch<'_>,
    needle: &str,
) -> Result<ToolbarHistoryPage, Error> {
    let connection = || {
        entries
            .iter()
            .filter(|entry| entry.connection_id == request.connection_id)
    };
    let mut groups: BTreeMap<Option<&str>, (u64, &QueryHistoryEntry)> = BTreeMap::new();
    let mut inventory_bytes = 0usize;
    let mut connection_total = 0;
    for entry in connection() {
        let key = history_database_label(&entry.database);
        if groups.len() >= KEEP && !groups.contains_key(&key) {
            return Err(Error::Unavailable);
        }
        let (count, newest) = groups.entry(key).or_insert_with(|| {
            inventory_bytes = inventory_bytes.saturating_add(key.map_or(0, str::len));
            (0, entry)
        });
        if inventory_bytes > MAX_INVENTORY_LABEL_BYTES {
            return Err(Error::Unavailable);
        }
        *count += 1;
        if chronology(entry, newest).is_gt() {
            *newest = entry;
        }
        connection_total += 1;
    }

    // Existence is decided before SQL filtering: an existing current
    // database with no matches is not an All fallback.
    let current = request
        .selected_database
        .and_then(history_database_label)
        .filter(|name| groups.contains_key(&Some(*name)));
    let scope = match (request.scope, current) {
        (ToolbarHistoryScope::Current, Some(name)) => {
            EffectiveToolbarScope::Current(name.to_owned())
        }
        (ToolbarHistoryScope::Current, None) => EffectiveToolbarScope::AllBecauseCurrentAbsent,
        (ToolbarHistoryScope::All, _) => EffectiveToolbarScope::All,
    };
    let effective_database = match &scope {
        EffectiveToolbarScope::Current(name) => Some(name.as_str()),
        _ => None,
    };
    let mut matched: Vec<_> = connection()
        .filter(|entry| {
            effective_database
                .is_none_or(|database| history_database_label(&entry.database) == Some(database))
        })
        .filter(|entry| contains_sql(&entry.sql, needle))
        .collect();
    let matched_total = matched.len() as u64;
    matched.sort_by(|a, b| chronology(b, a));

    let mut inventory: Vec<_> = groups.into_iter().collect();
    inventory.sort_by(|(key_a, (_, latest_a)), (key_b, (_, latest_b))| {
        chronology(latest_b, latest_a).then_with(|| key_a.cmp(key_b))
    });
    let groups = inventory
        .into_iter()
        .map(|(name, (total, _))| ToolbarHistoryGroup {
            database: name.map(str::to_owned),
            total,
        })
        .collect();

    Ok(ToolbarHistoryPage {
        effective_scope: scope,
        groups,
        connection_total,
        matched_total,
        entries: matched
            .into_iter()
            .take(PAGE_CAP)
            .map(|entry| ToolbarQueryHistoryEntry {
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
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests;
