

use std::cmp::Ordering;
use std::collections::BTreeSet;

use crate::i18n::t;
use crate::support::formatters::connection_timestamp_millis;

use super::backup_db_meta::db_label;
use super::backup_window_state::BackupConnection;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConnectionGroup {
    pub group: String,
    pub connections: Vec<BackupConnection>,
}

crate::state_macros::named_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum MatchReason {
        Name => "name",
        Host => "host",
        Database => "database",
        DatabaseType => "database-type",
    }
    fn as_str;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectionMatch {
    pub rank: u32,
    pub reason: MatchReason,
    pub context: String,
}

pub fn format_group_label(key: &str) -> String {
    match key {
        "preset:production" => t("newConn.groupProd").to_owned(),
        "preset:development" => t("newConn.groupDev").to_owned(),
        "preset:testing" => t("newConn.groupTest").to_owned(),
        _ => key.to_owned(),
    }
}

pub fn group_display_label(group: &str) -> String {
    if group.is_empty() {
        t("main.ungrouped").to_owned()
    } else {
        format_group_label(group)
    }
}

pub fn initial_expanded_groups(
    groups: &[String],
    connections: &[BackupConnection],
) -> BTreeSet<String> {
    let mut expanded = BTreeSet::new();
    for group in groups {
        expanded.insert(group.clone());
    }
    expanded.insert(String::new());
    for conn in connections {
        expanded.insert(conn.group.clone().unwrap_or_default());
    }
    expanded
}

fn normalize(value: &str) -> String {
    value.trim().to_lowercase()
}

fn match_candidate(
    value: Option<&str>,
    query: &str,
    reason: MatchReason,
    offset: u32,
) -> Option<ConnectionMatch> {
    let normalized = normalize(value.unwrap_or(""));
    if normalized.is_empty() || !normalized.contains(query) {
        return None;
    }
    let rank = if normalized == query {
        offset
    } else if normalized.starts_with(query) {
        offset + 1
    } else {
        offset + 2
    };
    Some(ConnectionMatch {
        rank,
        reason,
        context: value.unwrap_or("").to_owned(),
    })
}

fn connection_candidates(conn: &BackupConnection, query: &str) -> Vec<ConnectionMatch> {
    let mut out = Vec::new();
    let label = db_label(&conn.database_type);
    for candidate in [
        match_candidate(Some(&conn.name), query, MatchReason::Name, 0),
        match_candidate(conn.host.as_deref(), query, MatchReason::Host, 10),
        match_candidate(conn.database.as_deref(), query, MatchReason::Database, 20),
        match_candidate(
            Some(&conn.database_type),
            query,
            MatchReason::DatabaseType,
            30,
        ),
        match_candidate(Some(&label), query, MatchReason::DatabaseType, 30),
    ] {
        if let Some(candidate) = candidate {
            out.push(candidate);
        }
    }
    out
}

pub fn connection_match(conn: &BackupConnection, query: &str) -> Option<ConnectionMatch> {
    let normalized = normalize(query);
    if normalized.is_empty() {
        return None;
    }
    let mut candidates = connection_candidates(conn, &normalized);
    candidates.sort_by(|a, b| {
        a.rank
            .cmp(&b.rank)
            .then_with(|| a.reason.as_str().cmp(b.reason.as_str()))
            .then_with(|| a.context.to_lowercase().cmp(&b.context.to_lowercase()))
    });
    candidates.into_iter().next()
}

fn compare_base(a: &str, b: &str) -> Ordering {
    a.to_lowercase().cmp(&b.to_lowercase())
}

fn compare_ranked(
    a: &(BackupConnection, Option<ConnectionMatch>),
    b: &(BackupConnection, Option<ConnectionMatch>),
) -> Ordering {
    let a_rank = a.1.as_ref().map_or(u32::MAX, |m| m.rank);
    let b_rank = b.1.as_ref().map_or(u32::MAX, |m| m.rank);
    if a_rank != b_rank {
        return a_rank.cmp(&b_rank);
    }
    if a.0.pinned != b.0.pinned {
        return b.0.pinned.cmp(&a.0.pinned);
    }
    let a_time =
        a.0.last_connected_at
            .as_deref()
            .and_then(connection_timestamp_millis);
    let b_time =
        b.0.last_connected_at
            .as_deref()
            .and_then(connection_timestamp_millis);
    if a_time != b_time {
        return b_time.cmp(&a_time);
    }
    let group = compare_base(
        a.0.group.as_deref().unwrap_or(""),
        b.0.group.as_deref().unwrap_or(""),
    );
    if group != Ordering::Equal {
        return group;
    }
    let name = compare_base(&a.0.name, &b.0.name);
    if name != Ordering::Equal {
        return name;
    }
    a.0.id.cmp(&b.0.id)
}

pub fn rank_connections(connections: &[BackupConnection], query: &str) -> Vec<BackupConnection> {
    let normalized = normalize(query);
    let mut unique: Vec<&BackupConnection> = Vec::new();
    for conn in connections {
        if !unique.iter().any(|seen| seen.id == conn.id) {
            unique.push(conn);
        }
    }
    let mut ranked: Vec<(BackupConnection, Option<ConnectionMatch>)> = unique
        .into_iter()
        .map(|conn| {
            let matched = if normalized.is_empty() {
                None
            } else {
                connection_match(conn, &normalized)
            };
            (conn.clone(), matched)
        })
        .filter(|(_, matched)| normalized.is_empty() || matched.is_some())
        .collect();
    ranked.sort_by(compare_ranked);
    ranked.into_iter().map(|(conn, _)| conn).collect()
}

fn sort_connections_in_group(connections: &mut [BackupConnection]) {
    connections.sort_by(|a, b| b.pinned.cmp(&a.pinned));
}

pub fn group_connections(
    connections: &[BackupConnection],
    groups: &[String],
    search_query: &str,
) -> Vec<ConnectionGroup> {
    let searching = !search_query.trim().is_empty();
    let filtered: Vec<BackupConnection> = if searching {
        rank_connections(connections, search_query)
    } else {
        connections.to_vec()
    };
    let mut map: Vec<(String, Vec<BackupConnection>)> = Vec::new();
    for group in groups {
        if !map.iter().any(|(key, _)| key == group) {
            map.push((group.clone(), Vec::new()));
        }
    }
    for conn in filtered {
        let key = conn.group.clone().unwrap_or_default();
        match map.iter_mut().find(|(k, _)| *k == key) {
            Some((_, list)) => list.push(conn),
            None => map.push((key, vec![conn])),
        }
    }
    if !searching {
        for (_, list) in map.iter_mut() {
            sort_connections_in_group(list);
        }
    }
    let mut result = Vec::new();
    let seen: BTreeSet<&str> = groups.iter().map(String::as_str).collect();
    for group in groups {
        let conns = map
            .iter()
            .find(|(key, _)| key == group)
            .map(|(_, list)| list.clone())
            .unwrap_or_default();
        result.push(ConnectionGroup {
            group: group.clone(),
            connections: conns,
        });
    }
    for (key, conns) in &map {
        if !key.is_empty() && !seen.contains(key.as_str()) && !conns.is_empty() {
            result.push(ConnectionGroup {
                group: key.clone(),
                connections: conns.clone(),
            });
        }
    }
    if let Some((_, ungrouped)) = map.iter().find(|(key, _)| key.is_empty()) {
        if !ungrouped.is_empty() {
            result.push(ConnectionGroup {
                group: String::new(),
                connections: ungrouped.clone(),
            });
        }
    }
    result
}
