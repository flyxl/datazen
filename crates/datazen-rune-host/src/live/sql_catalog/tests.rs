use super::*;
use crate::live::tests::opened_sqlite_adapter;
use datazen_ui_api::native_batch_export::Relation;

#[test]
fn one_catalog_snapshot_pairs_the_native_tree_with_exact_real_sqlite_relations() {
    let scratch = tempfile::tempdir().unwrap();
    let host = opened_sqlite_adapter(scratch.path(), "live.db", false);
    let (driver, handle) = {
        let active = host.session.lock().unwrap();
        (
            active.driver.clone().unwrap(),
            active.handle.clone().unwrap(),
        )
    };
    let snapshot = host.sync_runtime.block_on(async {
        let before = read(driver.as_ref(), &handle).await.unwrap();
        assert!(before.table_targets.resolve("catalog_shared_view").is_err());
        driver
            .execute(
                &handle,
                "CREATE VIEW catalog_shared_view AS SELECT id FROM users",
            )
            .await
            .unwrap();
        read(driver.as_ref(), &handle).await.unwrap()
    });

    let database = snapshot
        .catalog
        .databases
        .iter()
        .find(|item| {
            item.schemas.iter().any(|schema| {
                schema
                    .views
                    .iter()
                    .any(|view| view == "catalog_shared_view")
            })
        })
        .expect("the real view is in the refreshed display tree");
    let schema = database
        .schemas
        .iter()
        .find(|schema| {
            schema
                .views
                .iter()
                .any(|view| view == "catalog_shared_view")
        })
        .unwrap();
    assert!(schema.tables.iter().any(|table| table == "users"));
    assert!(snapshot.databases.contains(&database.name));
    assert_eq!(
        snapshot
            .table_targets
            .resolve("catalog_shared_view")
            .unwrap()
            .database,
        database.name,
    );
    let exact = Relation {
        schema: schema.name.clone(),
        name: "catalog_shared_view".into(),
    };
    assert!(
        snapshot
            .table_targets
            .export_relation(&database.name, &exact)
            .unwrap()
            .is_view
    );
}
