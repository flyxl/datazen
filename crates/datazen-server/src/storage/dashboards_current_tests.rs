use super::*;
use datazen::shared::id::OrganizationId;

/// A writer on a separate SQLite connection can commit after binding
/// verification, but the admitted reader sees only its fixed snapshot.
#[test]
fn current_card_binding_and_retained_read_use_one_sqlite_snapshot() {
    let dir = std::env::temp_dir().join(format!(
        "datazen-dashboard-snapshot-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir(&dir).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(dir.clone());
    let path = dir.join("admin.sqlite");
    let store = Arc::new(AdminStore::open(&path).unwrap());
    store.migrate().unwrap();
    let writer = Connection::open(&path).unwrap();
    writer.execute_batch("
        INSERT INTO dashboards (organization_id,id,name,created_at,updated_at)
            VALUES ('org','board','Fixture','v1','v1');
        INSERT INTO widgets (organization_id,id,dashboard_id,title,workflow_id,view_mode,layout_x,layout_y,layout_w,layout_h,refresh_mode,created_at,updated_at)
            VALUES ('org','card','board','Card','flow','table',0,0,6,4,'manual','v1','v1');
        INSERT INTO widget_runs (organization_id,id,dashboard_id,widget_id,workflow_id,started_at,finished_at,status,row_count,columns_json,rows_json)
            VALUES ('org','record','board','card','flow','v1','v1','ok',1,'[\"v\"]','[[1]]');
    ").unwrap();
    let runs = ServerDashboardRuns::scoped(store, "org");
    let scope = OrganizationScope::new(OrganizationId::new("org"));
    let current = CurrentWidgetRead {
        workflow_id: "flow",
        board_updated_at: "v1",
    };
    let rows = runs
        .with_run_read(&scope, "board", "card", Some(current), |reader| {
            writer
                .execute_batch(
                    "
            BEGIN;
            UPDATE dashboards SET updated_at='v2' WHERE organization_id='org' AND id='board';
            UPDATE widgets SET workflow_id='new-flow' WHERE organization_id='org' AND id='card';
            UPDATE widget_runs SET rows_json='[[2]]' WHERE organization_id='org' AND id='record';
            COMMIT;
        ",
                )
                .unwrap();
            reader
                .query_row(
                    "SELECT rows_json FROM widget_runs WHERE organization_id='org' AND id='record'",
                    [],
                    |row| row.get::<_, String>(0),
                )
                .map_err(runs_backend)
        })
        .unwrap();
    assert_eq!(rows, "[[1]]");
    assert!(matches!(
        runs.list_run_index(&scope, "board", "card", 1, Some(current)),
        Err(DashboardRunsError::Changed)
    ));
    let next = CurrentWidgetRead {
        workflow_id: "new-flow",
        board_updated_at: "v2",
    };
    assert!(runs
        .list_run_index(&scope, "board", "card", 1, Some(next))
        .unwrap()
        .is_empty());
}
