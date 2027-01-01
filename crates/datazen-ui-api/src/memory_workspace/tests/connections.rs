use crate::{ConnectionDraft, MemoryWorkspace, QueryApi, SettingsApi, WorkspaceApi};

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

#[test]
fn only_demo_allocates_the_seeded_workspace() {
    fn rows_profile(workspace: &MemoryWorkspace) -> (usize, usize, usize, usize) {
        workspace
            .tables
            .iter()
            .fold((0, 0, 0, 0), |(rows, cells, slots, bytes), (_, table)| {
                (
                    rows + table.rows.len(),
                    cells + table.rows.iter().map(Vec::len).sum::<usize>(),
                    slots
                        + table.rows.capacity() * std::mem::size_of::<Vec<String>>()
                        + table.rows.iter().map(Vec::capacity).sum::<usize>()
                            * std::mem::size_of::<String>(),
                    bytes
                        + table
                            .rows
                            .iter()
                            .flatten()
                            .map(String::capacity)
                            .sum::<usize>(),
                )
            })
    }

    let demo = MemoryWorkspace::new();
    let mut hosted = MemoryWorkspace::empty();
    let demo_rows = rows_profile(&demo);
    assert_eq!((demo_rows.0, demo_rows.1), (101, 2122));
    assert_eq!(
        (
            demo.connections.len(),
            demo.tables.len(),
            demo.workflows.len()
        ),
        (2, 3, 3),
    );
    assert_eq!(
        (
            hosted.connections.capacity(),
            hosted.tables.capacity(),
            hosted.workflows.capacity()
        ),
        (0, 0, 0)
    );
    assert_eq!(rows_profile(&hosted), (0, 0, 0, 0));
    assert_eq!(hosted.read_settings(), demo.read_settings());
    assert!(hosted.connect("local").is_err());
    assert!(hosted.execute("SELECT 1").is_err());
    println!(
        "demo retained row payload: {} rows, {} cells, {} B row and cell slots, {} B UTF-8 capacity",
        demo_rows.0, demo_rows.1, demo_rows.2, demo_rows.3,
    );
}

#[test]
fn demo_fallback_uses_construction_not_inventory_contents() {
    let mut demo = MemoryWorkspace::default();
    demo.connections.clear();
    let mut hosted = MemoryWorkspace::empty();
    hosted
        .save_connection(&ConnectionDraft {
            name: "Known fixture".into(),
            engine: "postgres".into(),
            address: "127.0.0.1:6543".into(),
            ..ConnectionDraft::default()
        })
        .expect("only change the isolated fixture");
    assert!(demo.connections().is_empty());
    assert!(demo.allows_demo_fallback());
    assert_eq!(hosted.connections().len(), 1);
    assert!(!hosted.allows_demo_fallback());
}
