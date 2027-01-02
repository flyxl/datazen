use super::ConnectionStore;
use crate::workspace_state::catalog_deferred::DeferredDatabase;
use datazen_ui_api::{Catalog, DatabaseNode, SchemaNode};

fn catalog() -> Catalog {
    Catalog {
        databases: vec![DatabaseNode {
            name: "a".into(),
            schemas: Vec::new(),
        }],
    }
}

#[test]
fn pending_same_profile_reopen_preserves_old_scope_until_exact_bind() {
    let mut store = ConnectionStore::default();
    store.bind_active_session("same".into(), 7, catalog());
    store.begin_pending_open(8, "same".into());
    store.finish_pending_open(7);
    assert_eq!(store.connect_loading, Some(8));
    assert_eq!(store.connecting_connection_id.as_deref(), Some("same"));
    assert!(store.matches_session("same", 7));
    assert!(!store.matches_session("same", 8));
    store.finish_pending_open(8);
    assert_eq!(store.connect_loading, None);
    assert_eq!(store.connecting_connection_id, None);
    store.bind_active_session("same".into(), 8, catalog());
    assert!(store.matches_session("same", 8));
    assert!(!store.matches_session("same", 7));
    assert!(!store.matches_session("other", 8));
    store.clear_active_session();
    assert!(!store.matches_session("same", 8));
    assert!(store.desktop_catalog.is_none());
}

#[test]
fn deferred_catalog_admits_only_exact_session_and_database_then_moves_node() {
    let mut store = ConnectionStore::default();
    store.bind_active_session("same".into(), 9, catalog());
    store.set_deferred_catalogs(Some(vec!["a".into()]));
    store.begin_pending_open(10, "same".into());
    assert!(!store.begin_database_catalog_view("same", "a", |_| panic!("pending open")));
    store.clear_pending_open();
    assert!(!store.begin_database_catalog_view("other", "a", |_| panic!("wrong connection")));
    assert!(!store.begin_database_catalog_view("same", "a", |generation| {
        assert_eq!(generation, 9);
        false
    }));
    assert_eq!(store.database_catalog_status("same", "a"), Some(&DeferredDatabase::Unloaded));
    assert!(store.begin_database_catalog_view("same", "a", |generation| generation == 9));
    assert!(!store.begin_database_catalog_view("same", "a", |_| panic!("already loading")));

    let returned = DatabaseNode {
        name: "a".into(),
        schemas: vec![SchemaNode {
            name: "s".into(),
            tables: vec!["orders".into()],
            views: Vec::new(),
        }],
    };
    assert!(store
        .finish_database_catalog_view("same", 8, "a", Ok(returned.clone()))
        .is_none());
    assert!(store
        .finish_database_catalog_view("other", 9, "a", Ok(returned.clone()))
        .is_none());
    assert_eq!(store.database_catalog_status("same", "a"), Some(&DeferredDatabase::Loading));
    let wrong = DatabaseNode {
        name: "b".into(),
        schemas: Vec::new(),
    };
    let error = store
        .finish_database_catalog_view("same", 9, "a", Ok(wrong))
        .unwrap()
        .unwrap_err();
    assert_eq!(error, "The server returned a different database catalog.");
    store.finish_database_catalog_error("a".into(), error.clone());
    assert_eq!(
        store.database_catalog_status("same", "a"),
        Some(&DeferredDatabase::Failed(error))
    );
    assert!(store.begin_database_catalog_view("same", "a", |generation| generation == 9));
    assert_eq!(
        store.finish_database_catalog_view("same", 9, "a", Ok(returned)),
        Some(Ok(()))
    );
    assert!(store.database_catalog_status("same", "a").is_none());
    let catalog = store.desktop_catalog.as_ref().unwrap();
    assert_eq!(catalog.databases[0].schemas[0].tables, vec!["orders".to_owned()]);
    assert!(!store.begin_database_catalog_view("same", "a", |_| panic!("already loaded")));
    let late = store.desktop_catalog.as_ref().unwrap().databases[0].clone();
    assert!(store
        .finish_database_catalog_view("same", 9, "a", Ok(late))
        .is_none());
}

#[test]
fn stale_probe_and_value_search_receipts_do_not_replace_active_request() {
    use super::ProbeState;
    use datazen_ui_api::{ConnectionProbeError, ValueSearchHit};

    let mut store = ConnectionStore::default();
    store.connection_dialog_open = true;
    store.invalidate_connection_probe();
    let old_probe = store.connection_probe_id;
    store.invalidate_connection_probe();
    let new_probe = store.connection_probe_id;
    store.connection_probe = ProbeState::Pending;
    store.finish_connection_probe(old_probe, Err(ConnectionProbeError::AuthenticationFailed));
    assert_eq!(store.connection_probe, ProbeState::Pending);
    store.finish_connection_probe(new_probe, Ok(()));
    assert_eq!(store.connection_probe, ProbeState::Finished(Ok(())));
    store.connection_dialog_open = false;
    store.finish_connection_probe(new_probe, Err(ConnectionProbeError::CannotConnect));
    assert_eq!(store.connection_probe, ProbeState::Finished(Ok(())));

    store.bind_active_session("same".into(), 17, catalog());
    let old = store.next_value_search_generation();
    store.begin_value_search(old, "first".into());
    store.cancel_value_search();
    let new = store.next_value_search_generation();
    store.begin_value_search(new, "second".into());
    let hit = ValueSearchHit {
        table: "orders".into(),
        column: "id".into(),
        matches: 1,
    };
    store.finish_value_search(old, Err("stale".into()));
    assert_eq!(store.value_search_loading, Some(new));
    assert_eq!(store.value_search_query, "second");
    assert!(store.value_search_error.is_none());
    store.finish_value_search(new, Ok(vec![hit.clone()]));
    assert_eq!(store.value_search_loading, None);
    assert_eq!(store.value_search_hits, vec![hit]);
    assert!(store.matches_session("same", 17));
    assert!(!store.matches_session("same", new));
}
