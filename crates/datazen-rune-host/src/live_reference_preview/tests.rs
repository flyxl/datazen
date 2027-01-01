use super::*;
use datazen_ui_api::ports::ConnectionPort;
use datazen_ui_api::DesktopAdapter;
use std::sync::Arc;

#[test]
fn authored_titles_are_scoped_and_risky_labels_fall_back() {
    assert_eq!(
        authored_title(K::Workflow, "  财务报表 (月度) "),
        Some("财务报表 (月度)")
    );
    assert_eq!(authored_title(K::AiContext, "report"), None);
    for invalid in [
        "../fixture.db",
        "C:\\fixture.db",
        "<b>report</b>",
        "one\ntwo",
        "github_pat_example",
        "sk-example",
        "SELECT col FROM invoices",
        "secret value",
    ] {
        assert_eq!(authored_title(K::Dashboard, invalid), None);
    }
    assert_eq!(authored_title(K::Favorite, &"a".repeat(161)), None);
}

#[test]
fn real_adapter_keeps_distinct_duplicate_titles_and_hides_unsafe_titles() {
    let dir = tempfile::tempdir().unwrap();
    let repo =
        crate::FileConnectionRepository::open(&dir.path().join("connections.json")).unwrap();
    let adapter = LiveAdapter::with_data_dir(Arc::new(repo), dir.path());
    for (owner, label, sql) in [
        ("a", "Totals", "SELECT 1"),
        ("a", "Totals", "SELECT 2"),
        ("a", "../sensitive.db", "SELECT 3"),
        ("b", "Foreign", "SELECT 4"),
    ] {
        adapter.favorites.add(owner, label, sql).unwrap();
    }
    let preview = adapter.native_connection_reference_preview("a").unwrap();
    let favorites: Vec<_> = preview
        .points
        .iter()
        .filter(|p| p.source == Source::Favorite)
        .collect();
    assert_eq!(favorites.len(), 3);
    assert_eq!(
        favorites
            .iter()
            .filter(|p| p.display_title.as_deref() == Some("Totals"))
            .count(),
        2
    );
    assert_eq!(
        favorites
            .iter()
            .filter(|p| p.display_title.is_none())
            .count(),
        1
    );
    assert_eq!(
        favorites
            .iter()
            .map(|p| p.object_number)
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        3
    );
}

#[test]
fn real_adapter_partial_preview_redacts_and_never_changes_store() {
    let dir = tempfile::tempdir().unwrap();
    let repo =
        crate::FileConnectionRepository::open(&dir.path().join("connections.json")).unwrap();
    let adapter = LiveAdapter::with_data_dir(Arc::new(repo), dir.path());
    adapter
        .favorites
        .add("owner", "Billing reconciliation", "SELECT 'private'")
        .unwrap();
    adapter
        .favorites
        .add("other", "foreign-title", "SELECT 2")
        .unwrap();
    // Damage one independent source after boot: a missing history read
    // cannot suppress a proven favorite or authorize retargeting.
    let history = dir.path().join("query-history.json");
    std::fs::write(&history, b"{broken").unwrap();
    let preview = datazen_ui_api::ports::ConnectionPort::native_connection_reference_preview(
        &adapter, "owner",
    )
    .unwrap();
    assert_eq!(preview.coverage[&Source::History], Coverage::Unavailable);
    assert_eq!(preview.coverage[&Source::NamedView], Coverage::Unsupported);
    assert_eq!(preview.coverage[&Source::Favorite], Coverage::Inspected);
    assert_eq!(
        preview
            .points
            .iter()
            .filter(|p| p.source == Source::Favorite)
            .count(),
        1
    );
    assert_eq!(
        preview
            .points
            .iter()
            .find(|p| p.source == Source::Favorite)
            .unwrap()
            .display_title
            .as_deref(),
        Some("Billing reconciliation")
    );
    let display = format!("{preview:?}");
    for secret in [
        "Billing reconciliation",
        "foreign-title",
        "SELECT",
        "private",
        "{broken",
    ] {
        assert!(!display.contains(secret));
    }
    assert_eq!(std::fs::read(history).unwrap(), b"{broken");
    assert!(adapter.native_connection_reference_preview(" ").is_none());
}
