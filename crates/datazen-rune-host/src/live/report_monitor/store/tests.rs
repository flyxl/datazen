use super::*;

fn initial() -> Approval {
    Approval {
        grant: MonitorGrant {
            id: "grant-1".into(),
            dashboard_id: "board-1".into(),
            widget_id: "widget-1".into(),
            workflow_id: "recipe-1".into(),
            workflow_revision: "revision".into(),
            organization_id: "desktop".into(),
            service_principal: "monitor-1".into(),
            approved_by: "local".into(),
            scopes: vec![],
            actions: vec![],
            read_only: true,
            expires_at: chrono::Utc::now() + chrono::Duration::hours(1),
            revocation_version: 1,
            revoked: false,
        },
        profile_binding: "binding".into(),
        widget_created_at: "incarnation".into(),
    }
}

#[test]
fn accepted_occurrence_survives_restart_and_replaced_or_revoked_grants_cannot_claim() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("monitor.sqlite3");
    let store = Store::open(&path).unwrap();
    let first = store.authorize(initial()).unwrap();
    assert!(store.claim("occurrence-1", &first, 100, 100, 60).unwrap());
    drop(store);
    let store = Store::open(&path).unwrap();
    assert!(!store.claim("occurrence-1", &first, 100, 100, 60).unwrap());
    assert!(
        store
            .runs("board-1", "widget-1", "recipe-1", "incarnation", 1)
            .unwrap()
            .is_empty()
    );

    assert!(!store.claim("near-boundary", &first, 120, 123, 60).unwrap());

    let mut next = initial();
    next.grant.id = "grant-2".into();
    let next = store.authorize(next).unwrap();
    assert_eq!(next.grant.revocation_version, 2);
    assert!(store.by_id(&first.grant.id).unwrap().is_none());
    assert!(!store.claim("occurrence-2", &first, 160, 160, 60).unwrap());
    store.revoke("board-1", "widget-1").unwrap();
    assert!(!store.claim("occurrence-2", &next, 160, 160, 60).unwrap());
}
