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
    use datazen_ui_api::{
        AdapterDelivery, AdapterJob, ColumnFilter, ColumnSort, DesktopAdapter,
    };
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
