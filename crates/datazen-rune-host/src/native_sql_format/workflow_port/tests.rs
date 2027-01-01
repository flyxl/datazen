use super::*;
use datazen_ui_api::ports::{QueryPort, WorkflowPort};
use datazen_ui_api::DesktopAdapter;
use serde_json::json;
use std::{fs, time::Instant};

#[test]
fn live_workflow_format_uses_only_explicit_saved_kind_and_its_own_generation() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("connections.json");
    let mut profile = crate::store::test_support::sqlite_config("saved-pg", None);
    profile.database_type = "postgresql".into();
    profile.password = Some("synthetic unmigrated fixture".into());
    let before = serde_json::to_vec(&json!({"connections": [profile]})).unwrap();
    fs::write(&path, &before).unwrap();
    fs::write(
        crate::settings::settings_path(root.path()),
        json!({
            "customKeymap": {"formatSql": "Mod-Alt-F8"},
            "sqlFormatOptions": {"keywordCase": "upper"},
        })
        .to_string(),
    )
    .unwrap();
    let repository = Arc::new(FileConnectionRepository::open(&path).unwrap());
    let mut host = crate::LiveAdapter::with_file_repository(repository, root.path());
    assert_eq!(
        host.workflow_format_shortcut().as_deref(),
        Some("Mod-Alt-F8")
    );

    let first = WorkflowFormatGeneration(1);
    let selected = WorkflowFormatGeneration(2);
    let unrelated = WorkflowFormatGeneration(3);
    let request = |generation, id: &str, sql: &str| WorkflowFormatRequest {
        generation,
        saved_profile_id: id.into(),
        sql: sql.into(),
    };
    host.begin_workflow_format(request(first, "saved-pg", "select 0;"))
        .unwrap();
    host.cancel_workflow_format(first);
    host.begin_workflow_format(request(selected, "saved-pg", "select $$a;b$$;"))
        .unwrap();
    host.cancel_workflow_format(unrelated);
    assert!(host.poll_workflow_format(first).is_none());
    assert!(host.poll_workflow_format(unrelated).is_none());

    let take = |host: &mut crate::LiveAdapter, generation| {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            assert!(
                host.poll_native_sql_format().is_none(),
                "must not cross the Query audience"
            );
            if let Some(done) = host.poll_workflow_format(generation) {
                assert_eq!(done.generation, generation);
                break done.result;
            }
            assert!(
                Instant::now() < deadline,
                "Workflow formatter did not settle"
            );
            thread::sleep(Duration::from_millis(1));
        }
    };
    assert_eq!(take(&mut host, selected).unwrap(), "SELECT\n  $$a;b$$;");
    host.begin_workflow_format(request(unrelated, "missing", "select 7;"))
        .unwrap();
    assert_eq!(take(&mut host, unrelated), Err(Error::Rejected));
    assert!(
        host.poll_jobs().is_empty(),
        "no query/workflow execution event"
    );
    assert!(fs::read(&path).unwrap() == before);
    assert!(
        !path.with_added_extension("lock").exists(),
        "no repository write or credential migration"
    );
}
