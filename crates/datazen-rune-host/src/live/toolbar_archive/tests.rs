use super::*;
use crate::live::tests::opened_sqlite_adapter;
use datazen_ui_api::ToolbarQueryHistoryScope;

#[test]
fn query_history_checks_the_current_attachment_before_reading() {
    let temp = tempfile::tempdir().unwrap();
    let host = opened_sqlite_adapter(temp.path(), "live.db", true);
    let queries = FileQueryHistory::open(&temp.path().join("toolbar-history.json")).unwrap();
    let owner = QueuedSqlAdmission::snapshot(&host.session.lock().unwrap()).unwrap();
    let request = ToolbarQueryHistorySearchRequest {
        connection_id: owner.connection.clone(),
        scope: ToolbarQueryHistoryScope::All,
        selected_database: None,
        search: String::new(),
    };
    assert!(
        search(&host.session, &queries, Some(request.clone()), Some(&owner))
            .unwrap()
            .entries
            .is_empty()
    );
    assert!(matches!(
        search(&host.session, &queries, None, Some(&owner)),
        Err(ToolbarQueryHistorySearchError::InvalidSearch)
    ));

    host.session.lock().unwrap().generation += 1;
    assert!(matches!(
        search(&host.session, &queries, Some(request), Some(&owner)),
        Err(ToolbarQueryHistorySearchError::SessionChanged)
    ));
}

#[test]
fn favorites_checks_installed_root_and_current_attachment() {
    let temp = tempfile::tempdir().unwrap();
    let host = opened_sqlite_adapter(temp.path(), "live.db", true);
    let installed = Arc::new(FileFavorites::open(&temp.path().join("toolbar-favorites")).unwrap());
    let other = Arc::new(FileFavorites::open(&temp.path().join("other-root")).unwrap());
    let owner = favorites_owner(&host.session).unwrap();
    assert!(
        favorites(&host.session, &installed, Some(owner.clone()), &installed)
            .unwrap()
            .rows
            .is_empty()
    );
    assert!(matches!(
        favorites(&host.session, &installed, Some(owner.clone()), &other),
        Err(ToolbarFavoritesError::RootChanged)
    ));
    host.session.lock().unwrap().generation += 1;
    assert!(matches!(
        favorites(&host.session, &installed, Some(owner), &installed),
        Err(ToolbarFavoritesError::SessionChanged)
    ));
}
