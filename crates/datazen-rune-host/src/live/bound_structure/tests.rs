use super::*;

#[test]
fn ordinary_bound_columns_skip_unshown_ddl_but_a_real_view_keeps_its_definition() {
    use crate::live::tests::opened_sqlite_adapter;
    use datazen_ui_api::DesktopAdapter;
    use std::time::{Duration, Instant};

    fn delivery<T>(
        adapter: &mut LiveAdapter,
        mut selected: impl FnMut(AdapterDelivery) -> Option<T>,
    ) -> T {
        let until = Instant::now() + Duration::from_secs(15);
        loop {
            if let Some(reply) = adapter.poll_jobs().into_iter().find_map(&mut selected) {
                return reply;
            }
            assert!(
                Instant::now() < until,
                "the real SQLite worker did not answer"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    let temp = tempfile::tempdir().unwrap();
    let mut adapter = opened_sqlite_adapter(temp.path(), "live.db", false);
    let path = temp.path().join("live.db");
    let independent = rusqlite::Connection::open(path).unwrap();
    independent
        .execute_batch("CREATE VIEW exact_bound_view AS SELECT note AS view_payload FROM orders;")
        .unwrap();
    drop(independent);
    assert!(adapter.begin_job(AdapterJob::OpenConnection {
        generation: 2,
        id: "live".into(),
    }));
    delivery(&mut adapter, |reply| match reply {
        AdapterDelivery::ConnectionOpened {
            generation: 2,
            catalog,
            ..
        } => Some(catalog.unwrap()),
        _ => None,
    });

    let generation = adapter.session.lock().unwrap().generation;
    let target = |table: &str| Target {
        connection: "live".into(),
        session: generation,
        database: "main".into(),
        schema: "main".into(),
        table: table.into(),
    };
    let read_bound = |adapter: &mut LiveAdapter, generation, target: Target| {
        assert!(adapter.begin_job(AdapterJob::ReadBoundStructure {
            generation,
            target: target.clone(),
        }));
        delivery(adapter, |reply| match reply {
            AdapterDelivery::BoundStructure {
                generation: completed,
                target: owner,
                result,
            } if completed == generation && owner == target => Some(result.unwrap()),
            _ => None,
        })
    };
    let ordinary = read_bound(&mut adapter, 3, target("orders"));
    let view = read_bound(&mut adapter, 4, target("exact_bound_view"));
    let explicit = adapter.sync_runtime.block_on(async {
        let (driver, handle, physical) = {
            let session = adapter.session.lock().unwrap();
            (
                session.driver.clone().unwrap(),
                session.handle.clone().unwrap(),
                resolve(&target("orders"), &session).unwrap(),
            )
        };
        structure_view::relation_ddl(driver.as_ref(), &handle, "orders", &physical, "table").await
    });
    assert_eq!(ordinary.columns[2].name, "note");
    assert_eq!(ordinary.foreign_keys[0].target_table, "users");
    assert!(ordinary.ddl.is_empty(), "normal bound table has no DDL tab");
    assert!(view.column_error.is_none());
    assert_eq!(view.columns[0].name, "view_payload");
    assert!(view.ddl.contains("exact_bound_view") && view.ddl.contains("view_payload"));
    assert!(explicit.contains("CREATE TABLE") && explicit.contains("orders"));
}
