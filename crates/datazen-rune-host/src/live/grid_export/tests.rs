use super::*;
use datazen_ui_api::{native_grid_export::Page, ports::ExportPort};

#[test]
fn export_projects_unique_columns_in_picked_display_order() {
    let headers = ["a".into(), "b".into(), "c".into()];
    assert_eq!(
        column_indexes(&headers, &["c".into(), "a".into()]).unwrap(),
        [2, 0]
    );
    assert!(column_indexes(&headers, &["a".into(), "a".into()]).is_err());
    assert!(column_indexes(&headers, &["missing".into()]).is_err());
    assert!(column_indexes(&["a".into(), "a".into()], &["a".into()]).is_err());
}

#[test]
fn sqlite_grid_export_preserves_scope_projection_and_destination() {
    use datazen_ui_api::{AdapterDelivery, AdapterJob, ColumnFilter, ColumnSort, DesktopAdapter};
    use std::time::Duration;

    let root = tempfile::tempdir().expect("isolated export fixture");
    let mut adapter = super::super::tests::opened_sqlite_adapter(root.path(), "grid.db", true);
    assert!(adapter.begin_job(AdapterJob::ReadTable {
        generation: 2,
        table: "users".into(),
        page: 0,
        page_size: 2,
        sort: Some(ColumnSort {
            column: "id".into(),
            descending: true
        }),
        filter: Some(ColumnFilter {
            column: "name".into(),
            contains: "user-0".into()
        }),
        structured: Vec::new(),
    }));
    let page = (0..300)
        .find_map(|_| {
            let page = adapter
                .poll_jobs()
                .into_iter()
                .find_map(|delivery| match delivery {
                    AdapterDelivery::NativeTablePage { page, .. } => Some(page),
                    _ => None,
                });
            if page.is_none() {
                std::thread::sleep(Duration::from_millis(10));
            }
            page
        })
        .expect("table read delivered")
        .expect("read-only table opened");
    assert_eq!(page.page.rows.len(), 2);
    assert_eq!(page.page.rows[1][1], "user-08");

    let owner = Page {
        connection: "live".into(),
        session: 1,
        generation: 2,
        table: "users".into(),
        bound: None,
    };
    let request = |scope, name: &str, generation| Request {
        page: Page {
            generation,
            ..owner.clone()
        },
        scope,
        columns: vec!["name".into()],
        format: DataFormat::Csv,
        path: root.path().join(name),
    };
    let run = |adapter: &mut super::super::LiveAdapter, request| {
        let job = adapter
            .begin_native_grid_export(request)
            .expect("export queued");
        job.result
            .recv_timeout(Duration::from_secs(5))
            .expect("export settled")
    };
    assert!(matches!(
        run(
            &mut adapter,
            request(Scope::Loaded(vec![1]), "selected.csv", 2)
        ),
        Outcome::Saved
    ));
    assert_eq!(
        std::fs::read_to_string(root.path().join("selected.csv"))
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        ["name", "user-08"]
    );
    assert!(matches!(
        run(&mut adapter, request(Scope::Filtered, "filtered.csv", 2)),
        Outcome::Saved
    ));
    let actual = std::fs::read_to_string(root.path().join("filtered.csv")).unwrap();
    let expected = std::iter::once("name".to_owned())
        .chain((0..10).rev().map(|index| format!("user-{index:02}")))
        .collect::<Vec<_>>();
    assert_eq!(actual.lines().collect::<Vec<_>>(), expected);
    assert!(matches!(
        run(&mut adapter, request(Scope::Entire, "entire.csv", 2)),
        Outcome::Saved
    ));
    assert_eq!(
        std::fs::read_to_string(root.path().join("entire.csv"))
            .unwrap()
            .lines()
            .count(),
        61
    );
    assert!(matches!(
        run(&mut adapter, request(Scope::Entire, "filtered.csv", 2)),
        Outcome::Failed(_)
    ));
    assert_eq!(
        std::fs::read_to_string(root.path().join("filtered.csv")).unwrap(),
        actual
    );
    assert!(matches!(
        run(&mut adapter, request(Scope::Entire, "stale.csv", 1)),
        Outcome::Failed(_)
    ));
    assert!(!root.path().join("stale.csv").exists());

    let (work, job) = Work::new(request(Scope::Entire, "cancelled.csv", 2));
    job.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(adapter
        .jobs
        .get_mut()
        .unwrap()
        .send(super::super::HostJob::GridExport {
            work,
            #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
            owner,
        })
        .is_ok());
    assert!(matches!(
        job.result.recv_timeout(Duration::from_secs(5)).unwrap(),
        Outcome::Aborted
    ));
    assert!(!root.path().join("cancelled.csv").exists());
}

#[test]
fn sqlite_loaded_update_revalidates_filtered_page_and_refuses_stale_or_partial_output() {
    use datazen_ui_api::{AdapterDelivery, AdapterJob, ColumnFilter, ColumnSort, DesktopAdapter};
    use std::time::Duration;

    let root = tempfile::tempdir().unwrap();
    let mut adapter =
        super::super::tests::opened_sqlite_adapter(root.path(), "verified-grid.db", true);
    assert!(adapter.supports_verified_sql_update_export());
    let independent = rusqlite::Connection::open(root.path().join("verified-grid.db")).unwrap();
    let read = |adapter: &mut super::super::LiveAdapter, generation, page| {
        assert!(adapter.begin_job(AdapterJob::ReadTable {
            generation,
            table: "users".into(),
            page,
            page_size: 2,
            sort: Some(ColumnSort {
                column: "id".into(),
                descending: true
            }),
            filter: Some(ColumnFilter {
                column: "name".into(),
                contains: "user-0".into()
            }),
            structured: Vec::new(),
        }));
        (0..300)
            .find_map(|_| {
                let page = adapter
                    .poll_jobs()
                    .into_iter()
                    .find_map(|delivery| match delivery {
                        AdapterDelivery::NativeTablePage { page, .. } => Some(page),
                        _ => None,
                    });
                if page.is_none() {
                    std::thread::sleep(Duration::from_millis(10));
                }
                page
            })
            .expect("real page delivered")
            .expect("real page available")
    };
    let run = |adapter: &mut super::super::LiveAdapter, req| {
        adapter
            .begin_native_grid_export(req)
            .expect("actual export queued")
            .result
            .recv_timeout(Duration::from_secs(8))
            .expect("export settled")
    };
    let first = read(&mut adapter, 2, 0);
    assert_eq!(first.page.rows[1][1], "user-08");
    let owner = Page {
        connection: "live".into(),
        session: 1,
        generation: 2,
        table: "users".into(),
        bound: None,
    };
    let request = |generation, scope, columns: &[&str], name: &str| Request {
        page: Page {
            generation,
            ..owner.clone()
        },
        scope,
        columns: columns.iter().map(|column| (*column).to_owned()).collect(),
        format: DataFormat::SqlUpdate,
        path: root.path().join(name),
    };
    let snapshot = || {
        independent
            .query_row("SELECT COUNT(*) FROM users", [], |row| row.get::<_, i64>(0))
            .unwrap()
    };
    assert_eq!(snapshot(), 60);
    assert!(matches!(
        run(
            &mut adapter,
            request(2, Scope::Loaded(vec![1]), &["name", "id"], "first.sql")
        ),
        Outcome::Saved
    ));
    let first_script = std::fs::read_to_string(root.path().join("first.sql")).unwrap();
    let first_lines = first_script
        .lines()
        .filter(|line| line.starts_with("UPDATE "))
        .collect::<Vec<_>>();
    assert_eq!(
        first_lines,
        ["UPDATE \"users\" SET \"name\" = CAST(X'757365722d3038' AS TEXT) WHERE \"id\" = 8;"]
    );
    assert!(matches!(
        run(
            &mut adapter,
            request(2, Scope::Loaded(vec![1]), &["name"], "partial.sql")
        ),
        Outcome::Failed(_)
    ));
    assert!(!root.path().join("partial.sql").exists());
    assert!(matches!(
        run(
            &mut adapter,
            request(
                2,
                Scope::Loaded(vec![1, 1]),
                &["name", "id"],
                "duplicate.sql"
            )
        ),
        Outcome::Failed(_)
    ));
    assert!(!root.path().join("duplicate.sql").exists());
    assert!(matches!(
        run(
            &mut adapter,
            request(2, Scope::Loaded(vec![1]), &["name", "id"], "first.sql")
        ),
        Outcome::Failed(_)
    ));
    assert_eq!(
        std::fs::read_to_string(root.path().join("first.sql")).unwrap(),
        first_script
    );
    let next = read(&mut adapter, 3, 1);
    assert_eq!(next.page.rows[0][1], "user-07");
    assert!(matches!(
        run(
            &mut adapter,
            request(3, Scope::Loaded(vec![0]), &["name", "id"], "next.sql")
        ),
        Outcome::Saved
    ));
    assert!(std::fs::read_to_string(root.path().join("next.sql"))
        .unwrap()
        .contains("WHERE \"id\" = 7;"));
    assert!(matches!(
        run(
            &mut adapter,
            request(3, Scope::Filtered, &["name", "id"], "filtered.sql")
        ),
        Outcome::Saved
    ));
    assert_eq!(
        std::fs::read_to_string(root.path().join("filtered.sql"))
            .unwrap()
            .lines()
            .filter(|line| line.starts_with("UPDATE "))
            .count(),
        10
    );
    assert_eq!(snapshot(), 60);
    independent
        .execute("INSERT INTO users(id,name) VALUES (99,'user-099')", [])
        .unwrap();
    assert!(matches!(
        run(
            &mut adapter,
            request(3, Scope::Loaded(vec![0]), &["name", "id"], "stale.sql")
        ),
        Outcome::Failed(_)
    ));
    assert!(!root.path().join("stale.sql").exists());
    assert_eq!(snapshot(), 61);
    assert_eq!(
        independent
            .query_row("SELECT name FROM users WHERE id=7", [], |row| row
                .get::<_, String>(0))
            .unwrap(),
        "user-07"
    );
    independent
        .execute("DELETE FROM users WHERE id=99", [])
        .unwrap();
    assert_eq!(snapshot(), 60);
    let (work, job) = Work::new(request(
        3,
        Scope::Loaded(vec![0]),
        &["name", "id"],
        "cancelled.sql",
    ));
    job.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(adapter
        .jobs
        .get_mut()
        .unwrap()
        .send(super::super::HostJob::GridExport {
            work,
            #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
            owner: Page {
                generation: 3,
                ..owner
            },
        })
        .is_ok());
    assert!(matches!(
        job.result.recv_timeout(Duration::from_secs(8)).unwrap(),
        Outcome::Aborted
    ));
    assert!(!root.path().join("cancelled.sql").exists());
}
