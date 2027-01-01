//! Aggregate the real Native stores only. No writer, checked-out connection,
//! credential, connection draft, or approval ticket enters this boundary.
use super::LiveAdapter;
use datazen::connection::impact::{ConnectionImpact, ReferenceCoverage as C, ReferenceKind as K};
use datazen_ui_api::native_reference_preview::{Coverage, Point, Preview, Source};
use std::collections::BTreeMap;

impl LiveAdapter {
    pub(super) fn read_native_reference_preview(&self, id: &str) -> Option<Preview> {
        if id.trim().is_empty() {
            return None;
        }
        let mut report = crate::dashboards::persistent_workflow_and_dashboard_impact(
            &self.workflow_edit_store,
            &self.dashboard_store,
            &self.favorites,
            id,
        );
        super::live_migration_profiles::collect_connection_impact(&self.data_dir, id, &mut report);
        #[cfg(target_os = "linux")]
        {
            crate::native_mcp::collect_connection_impact(&self.data_dir, id, &mut report);
            crate::history::collect_connection_impact(&self.data_dir, id, &mut report);
        }
        Some(project(report))
    }
}

fn source(k: K) -> Source {
    match k {
        K::Workflow => Source::Workflow,
        K::Dashboard => Source::Dashboard,
        K::MigrationPreset => Source::MigrationPreset,
        K::MigrationCheckpoint => Source::MigrationCheckpoint,
        K::Favorite => Source::Favorite,
        K::NamedView => Source::NamedView,
        K::McpPermission => Source::McpPermission,
        K::OAuthGrant => Source::OAuthGrant,
        K::AiContext => Source::AiContext,
        K::History => Source::History,
        K::UiPreference => Source::UiPreference,
    }
}

fn project(mut report: ConnectionImpact) -> Preview {
    report.sort_and_dedup();
    let coverage = K::ALL
        .into_iter()
        .map(|k| {
            let value = match report.coverage.get(&k) {
                Some(C::Inspected) => Coverage::Inspected,
                Some(C::NotApplicable) => Coverage::NotApplicable,
                Some(C::Unsupported) => Coverage::Unsupported,
                _ => Coverage::Unavailable,
            };
            (source(k), value)
        })
        .collect();
    let mut objects = BTreeMap::new();
    let points = report
        .references
        .into_iter()
        .map(|r| {
            let historical_count = if r.kind == K::History {
                r.label
                    .rsplit_once(" (")
                    .and_then(|(_, n)| n.strip_suffix(')'))
                    .and_then(|n| n.parse().ok())
            } else {
                None
            };
            let role = if r.kind == K::History {
                match r.id.as_str() {
                    "queryHistory" => "queryHistory",
                    "migrationHistory" => "migrationHistory",
                    _ => "historicalOwner",
                }
                .to_owned()
            } else {
                r.role
            };
            let display_title = authored_title(r.kind, &r.label).map(str::to_owned);
            let next = objects.len() + 1;
            let object_number = *objects.entry((r.kind, r.parent_id, r.id)).or_insert(next);
            Point {
                source: source(r.kind),
                object_number,
                display_title,
                role,
                historical_count,
            }
        })
        .collect();
    Preview { coverage, points }
}

/// Only typed titles on already-scoped records. Prefer a kind/ordinal when
/// text resembles a path, markup, credential, or executable statement.
fn authored_title(kind: K, raw: &str) -> Option<&str> {
    if !matches!(
        kind,
        K::Workflow | K::Dashboard | K::MigrationPreset | K::Favorite
    ) || raw.len() > 160
        || raw.chars().any(char::is_control)
    {
        return None;
    }
    let title = raw.trim();
    if title.is_empty()
        || !title.chars().all(|c| {
            c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '(' | ')' | '&' | '·')
        })
    {
        return None;
    }
    let folded = title.to_ascii_lowercase();
    if folded.starts_with('.')
        || folded.contains("github_pat_")
        || folded.contains("ghp_")
        || folded.contains("sk-")
        || folded.contains("password")
        || folded.contains("credential")
        || folded.contains("secret")
        || folded.split_ascii_whitespace().next().is_some_and(|first| {
            matches!(
                first,
                "select"
                    | "insert"
                    | "update"
                    | "delete"
                    | "drop"
                    | "create"
                    | "alter"
                    | "truncate"
                    | "with"
                    | "pragma"
            )
        })
    {
        return None;
    }
    Some(title)
}

#[cfg(all(test, target_os = "linux"))]
#[path = "live_reference_preview/tests.rs"]
mod tests;
