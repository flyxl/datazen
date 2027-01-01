use crate::{ConnectionDraft, MemoryWorkspace, WorkspaceApi};

#[test]
fn the_catalog_reports_three_levels_in_a_stable_order() {
    let mut workspace = MemoryWorkspace::new();
    assert!(
        workspace.catalog().databases.is_empty(),
        "no session, no catalog"
    );
    workspace.connect("local").unwrap();
    let catalog = workspace.catalog();
    assert_eq!(catalog.databases.len(), 1);
    assert_eq!(catalog.databases[0].name, "local");
    let schemas = &catalog.databases[0].schemas;
    assert_eq!(schemas.len(), 2, "two schemas");
    assert_eq!(schemas[0].name, "public");
    assert_eq!(schemas[0].tables, vec!["customers", "orders"]);
    assert_eq!(schemas[1].name, "analytics");
    assert_eq!(schemas[1].tables, vec!["catalog"]);
    assert_eq!(
        workspace.catalog(),
        catalog,
        "the order is stable across calls"
    );
}

#[test]
fn a_connection_without_an_address_cannot_be_saved() {
    let mut workspace = MemoryWorkspace::new();
    let before = workspace.connections().len();
    let draft = |name: &str, engine: &str, address: &str| ConnectionDraft {
        name: name.into(),
        engine: engine.into(),
        address: address.into(),
        ..ConnectionDraft::default()
    };
    assert!(workspace
        .save_connection(&draft("Remote", "postgres", ""))
        .is_err());
    assert!(workspace
        .save_connection(&draft("Remote", "postgres", "   "))
        .is_err());
    assert_eq!(workspace.connections().len(), before, "nothing was saved");

    // The credential fields ride along without changing the memory
    // port's semantics (E5: the draft is the shared shape).
    let mut postgres = draft("Remote Postgres", "postgres", "db.example.com:5432");
    postgres.username = "app".into();
    postgres.database = "analytics".into();
    workspace.save_connection(&postgres).unwrap();
    let saved = workspace.connections().last().unwrap();
    assert_eq!(saved.id, "remote-postgres");
    assert_eq!(saved.name, "Remote Postgres");
    assert_eq!(saved.engine, "postgres");
    assert_eq!(workspace.connections().len(), before + 1);

    // A duplicate name gets its own id; both are in the port, not the keychain.
    workspace
        .save_connection(&draft("Remote Postgres", "mysql", "db2.example.com:3306"))
        .unwrap();
    assert_eq!(
        workspace.connections().last().unwrap().id,
        "remote-postgres-2"
    );
}

#[test]
fn replica_session_omits_the_demo_analytics_schema() {
    // The still-used demo connection/catalog behavior is distinct from the
    // retired pretend Sync/SchemaDiff execution.
    let mut workspace = MemoryWorkspace::new();
    workspace.connect("replica").unwrap();
    let session = workspace.session().unwrap();
    assert!(session.tables.contains(&"customers".to_owned()));
    assert!(!session.tables.contains(&"catalog".to_owned()));
}
