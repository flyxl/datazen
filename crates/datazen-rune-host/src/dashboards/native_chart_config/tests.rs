use super::*;
use datazen_ui_api::{ChartType, NativeDashboardQueryRefresh};
use serde_json::{json, Value};
use std::{fs, path::PathBuf};

fn source(name: &str) -> NativeQueryArtifact {
    NativeQueryArtifact {
        execution_id: format!("execution-{name}"),
        artifact_id: format!("artifact-{name}"),
        statement_index: 0,
        columns: vec!["category".into(), "amount".into()],
        row_count: 2,
        writable_keys: vec![],
    }
}

fn fixture(opaque: bool) -> (tempfile::TempDir, PathBuf, FileDashboardStore) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dashboards.json");
    let board = super::super::dashboard_rules::dashboard_to_record(
        &super::super::empty_dashboard("board", "Chart fixture"),
    );
    let mut widgets = Vec::new();
    let mut captures = Vec::new();
    for id in ["widget", "neighbor"] {
        let mut config = serde_json::to_value(ChartConfig {
            x_axis: Some("category".into()),
            y_axes: vec!["amount".into()],
            ..ChartConfig::default()
        })
        .unwrap();
        if opaque {
            config["futureOption"] = json!({"detail": [1, "keep"]});
        }
        let mut row = serde_json::to_value(WidgetRecord {
            id: id.into(),
            dashboard_id: "board".into(),
            title: "Shared title".into(),
            workflow_id: format!("flow-{id}"),
            view_mode: "chart".into(),
            chart_config_json: Some(serde_json::to_string(&config).unwrap()),
            layout_x: 0,
            layout_y: 0,
            layout_w: 2,
            layout_h: 2,
            refresh_mode: "manual".into(),
            refresh_sec: None,
            alert_json: None,
            enabled: true,
            sort_order: if id == "widget" { 0 } else { 1 },
            created_at: "created".into(),
            updated_at: "before".into(),
        })
        .unwrap();
        if opaque {
            row["unknownWidgetField"] = json!(["keep", id]);
        }
        widgets.push(row);
        captures.push(json!({ "boardId":"board", "widgetId":id,
            "workflowId":format!("flow-{id}"), "source":source(id),
            "refreshBinding":"a".repeat(64) }));
    }
    // Older legitimate representation has an explicit empty capture
    // category. This chart write must not normalize it away.
    let mut document =
        json!({"dashboards":[board], "widgets":widgets, "query_captures":captures});
    if opaque {
        document["workflow_captures"] = json!([]);
    }
    fs::write(&path, serde_json::to_vec_pretty(&document).unwrap()).unwrap();
    let store = FileDashboardStore::open(&path).unwrap();
    (dir, path, store)
}

fn proposal(store: &FileDashboardStore, id: &str) -> Update {
    let workflow_id = format!("flow-{id}");
    let (_, config, revision, _) = store.query_chart("board", id, &workflow_id).unwrap();
    Update {
        board_id: "board".into(),
        widget_id: id.into(),
        workflow_id,
        expected: revision.unwrap(),
        config,
    }
}

fn view_request(
    store: &FileDashboardStore,
    id: &str,
    display: ProjectionDisplay,
) -> (NativeDashboardQueryViewUpdate, NativeQueryArtifact) {
    let workflow_id = format!("flow-{id}");
    let (source, _, expected, _) = store.query_chart("board", id, &workflow_id).unwrap();
    let scope = store.query_run_scope("board", id, &workflow_id).unwrap();
    (
        NativeDashboardQueryViewUpdate {
            board_id: "board".into(),
            widget_id: id.into(),
            workflow_id,
            scope,
            expected: expected.unwrap(),
            display,
        },
        source,
    )
}

#[test]
fn retained_display_patch_reopens_and_preserves_all_bytes_except_the_owned_chart_config_field()
{
    let (_dir, path, store) = fixture(true);
    let before = fs::read_to_string(&path).unwrap();
    let original: Value = serde_json::from_str(&before).unwrap();
    let raw_config = original["widgets"][0]["chartConfigJson"].as_str().unwrap();
    let (request, source) = view_request(&store, "widget", ProjectionDisplay::Table);
    let (neighbor, neighbor_source) =
        view_request(&store, "neighbor", ProjectionDisplay::Table);
    let stale_store = FileDashboardStore::open(&path).unwrap();
    assert_eq!(
        store.update_retained_query_view(&request, &neighbor_source),
        Err(Error::Stale)
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
    assert!(matches!(
        store.update_retained_query_view(&request, &source),
        Ok(Outcome::Updated { .. })
    ));
    let after = fs::read_to_string(&path).unwrap();
    let parsed: Value = serde_json::from_str(&after).unwrap();
    let updated = parsed["widgets"][0]["chartConfigJson"].as_str().unwrap();
    assert_eq!(
        after.replacen(
            &serde_json::to_string(updated).unwrap(),
            &serde_json::to_string(raw_config).unwrap(),
            1
        ),
        before
    );
    assert_eq!(parsed["widgets"][0]["viewMode"], "chart");
    assert_eq!(parsed["query_captures"], original["query_captures"]);
    assert_eq!(
        stale_store.update_retained_query_view(&neighbor, &neighbor_source),
        Err(Error::Stale)
    );
    assert_eq!(
        store.update_retained_query_view(&request, &source),
        Err(Error::Stale)
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), after);
    let reopened = FileDashboardStore::open(&path).unwrap();
    assert_eq!(
        reopened
            .query_chart("board", "widget", "flow-widget")
            .unwrap()
            .3,
        ProjectionDisplay::Table
    );
    assert_eq!(
        reopened
            .query_chart("board", "neighbor", "flow-neighbor")
            .unwrap()
            .3,
        ProjectionDisplay::Chart
    );
    let (noop, source) = view_request(&reopened, "widget", ProjectionDisplay::Table);
    assert!(matches!(
        reopened.update_retained_query_view(&noop, &source),
        Ok(Outcome::Unchanged { .. })
    ));
    assert_eq!(fs::read_to_string(&path).unwrap(), after);
    let mut axis = proposal(&reopened, "widget");
    axis.config.color_scheme = "warm".into();
    reopened.update_query_chart_config(&axis).unwrap();
    assert_eq!(
        FileDashboardStore::open(&path)
            .unwrap()
            .query_chart("board", "widget", "flow-widget")
            .unwrap()
            .3,
        ProjectionDisplay::Table
    );
}

#[test]
fn retained_preference_does_not_follow_a_reincarnated_capture_with_reused_ids() {
    let (_dir, path, store) = fixture(false);
    let (request, source) = view_request(&store, "widget", ProjectionDisplay::Table);
    store.update_retained_query_view(&request, &source).unwrap();
    let disk = fs::read(&path).unwrap();
    let mut replaced: Value = serde_json::from_slice(&disk).unwrap();
    replaced["query_captures"][0]["incarnation"] = json!(uuid::Uuid::new_v4());
    fs::write(&path, serde_json::to_vec(&replaced).unwrap()).unwrap();
    let reopened = FileDashboardStore::open(&path).unwrap();
    assert_ne!(
        reopened
            .query_run_scope("board", "widget", "flow-widget")
            .unwrap(),
        request.scope
    );
    assert_eq!(
        reopened
            .query_chart("board", "widget", "flow-widget")
            .unwrap()
            .3,
        ProjectionDisplay::Chart
    );
    assert_eq!(
        reopened.update_retained_query_view(&request, &source),
        Err(Error::Stale)
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap(),
        replaced
    );
}

#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
#[test]
fn captured_query_add_inserts_a_distinct_lifetime_and_preserves_original_bytes_and_runs() {
    let (_dir, path, store) = fixture(true);
    let scope = super::super::host_scope();
    let first = store.prepare_manual_report(&scope, "board").unwrap();
    let choice = store.captured_add_sources(&first).unwrap().remove(0);
    let old = fs::read_to_string(&path).unwrap();
    let wrong = store.prepare_manual_report(&scope, "board").unwrap();
    use datazen_ui_api::native_dashboard_widget_edit::Error as EditError;
    assert_eq!(
        store.commit_captured_query_add(wrong, &choice, "same", || false),
        Err(EditError::Stale)
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), old);
    let stale = store.prepare_manual_report(&scope, "board").unwrap();
    let id = store
        .commit_captured_query_add(first, &choice, "same", || true)
        .unwrap();
    assert_ne!(id, choice.widget);
    assert_eq!(
        store.commit_captured_query_add(stale, &choice, "other", || true),
        Err(EditError::Stale)
    );
    let after = fs::read_to_string(&path).unwrap();
    let before_value: serde_json::Value = serde_json::from_str(&old).unwrap();
    let after_value: serde_json::Value = serde_json::from_str(&after).unwrap();
    assert_eq!(
        after_value["widgets"].as_array().unwrap()[..2],
        before_value["widgets"].as_array().unwrap()[..]
    );
    assert_eq!(
        after_value["query_captures"].as_array().unwrap()[..2],
        before_value["query_captures"].as_array().unwrap()[..]
    );
    let (source, _, revision, _) = store.query_chart("board", &id, &choice.workflow).unwrap();
    assert_eq!(source, choice.artifact);
    let lifetime = store
        .query_run_scope("board", &id, &choice.workflow)
        .unwrap();
    assert!(lifetime != choice.scope);
    assert!(store.query_run_index(&lifetime).unwrap().is_empty());
    assert!(store.query_view_is_current(
        "board",
        &id,
        &choice.workflow,
        &lifetime,
        &revision.unwrap()
    ));
}

#[test]
fn presentation_proof_never_accepts_another_capture_or_stale_disk_revision() {
    let (_dir, path, store) = fixture(true);
    let request = proposal(&store, "widget");
    let scope = store
        .query_run_scope("board", "widget", "flow-widget")
        .unwrap();
    let other = store
        .query_run_scope("board", "neighbor", "flow-neighbor")
        .unwrap();
    let old = fs::read(&path).unwrap();
    assert!(store.query_view_is_current(
        "board",
        "widget",
        "flow-widget",
        &scope,
        &request.expected
    ));
    assert!(!store.query_view_is_current(
        "board",
        "widget",
        "flow-widget",
        &other,
        &request.expected
    ));
    assert!(!store.query_view_is_current(
        "board",
        "neighbor",
        "flow-neighbor",
        &scope,
        &request.expected
    ));
    assert_eq!(fs::read(&path).unwrap(), old);
    let newer =
        std::str::from_utf8(&old)
            .unwrap()
            .replacen("Shared title", "Different title", 1);
    assert_ne!(newer.as_bytes(), old);
    fs::write(&path, &newer).unwrap();
    assert!(!store.query_view_is_current(
        "board",
        "widget",
        "flow-widget",
        &scope,
        &request.expected
    ));
    assert_eq!(fs::read_to_string(path).unwrap(), newer);
}

#[test]
fn config_saves_only_owned_chart_and_preserves_opaque_catalog() {
    let (_dir, path, store) = fixture(true);
    let before = fs::read(&path).unwrap();
    let mut req = proposal(&store, "widget");
    let other = proposal(&store, "neighbor");
    assert_eq!(
        store.update_query_chart_config(&req),
        Ok(Outcome::Unchanged {
            revision: req.expected.clone()
        })
    );
    assert_eq!(fs::read(&path).unwrap(), before);
    req.config.chart_type = ChartType::Line;
    let receipt = store.update_query_chart_config(&req).unwrap();
    let Outcome::Updated { revision } = receipt else {
        panic!("no chart replacement");
    };
    assert_ne!(revision, req.expected);
    let updated = fs::read(&path).unwrap();
    let old: Value = serde_json::from_slice(&before).unwrap();
    let new: Value = serde_json::from_slice(&updated).unwrap();
    for key in ["dashboards", "query_captures", "workflow_captures"] {
        assert_eq!(old[key], new[key]);
    }
    assert_eq!(new["widgets"][1], old["widgets"][1]);
    let before_raw = raw_fields(std::str::from_utf8(&before).unwrap()).unwrap();
    let after_raw = raw_fields(std::str::from_utf8(&updated).unwrap()).unwrap();
    let before_widgets: Vec<Box<RawValue>> =
        serde_json::from_str(before_raw["widgets"].get()).unwrap();
    let after_widgets: Vec<Box<RawValue>> =
        serde_json::from_str(after_raw["widgets"].get()).unwrap();
    assert_eq!(before_widgets[1].get(), after_widgets[1].get());
    assert_eq!(
        new["widgets"][0]["unknownWidgetField"],
        old["widgets"][0]["unknownWidgetField"]
    );
    assert_eq!(
        new["widgets"][0]["createdAt"],
        old["widgets"][0]["createdAt"]
    );
    let before_config: Value =
        serde_json::from_str(old["widgets"][0]["chartConfigJson"].as_str().unwrap()).unwrap();
    let after_config: Value =
        serde_json::from_str(new["widgets"][0]["chartConfigJson"].as_str().unwrap()).unwrap();
    assert_eq!(before_config["futureOption"], after_config["futureOption"]);
    assert_eq!(after_config["chartType"], "line");
    assert_eq!(proposal(&store, "neighbor").expected, other.expected);
    let reopened = FileDashboardStore::open(&path).unwrap();
    assert_eq!(proposal(&reopened, "widget").config, req.config);
    assert_eq!(proposal(&reopened, "widget").expected, revision);
    assert_eq!(store.update_query_chart_config(&req), Err(Error::Stale));
    assert_eq!(fs::read(&path).unwrap(), updated);
}

#[test]
fn config_rejects_same_widget_stale_after_capture_refresh_and_bad_axis() {
    let (_dir, path, store) = fixture(false);
    let mut req = proposal(&store, "widget");
    let before = fs::read(&path).unwrap();
    let mut wrong_target = proposal(&store, "neighbor");
    wrong_target.expected = req.expected.clone();
    assert_eq!(
        store.update_query_chart_config(&wrong_target),
        Err(Error::Stale)
    );
    req.config.x_axis = Some("not-in-retained-output".into());
    assert_eq!(
        store.update_query_chart_config(&req),
        Err(Error::InvalidConfig)
    );
    assert_eq!(fs::read(&path).unwrap(), before);

    let update = NativeDashboardQueryRefresh {
        epoch: 1,
        board_id: req.board_id.clone(),
        widget_id: req.widget_id.clone(),
        workflow_id: req.workflow_id.clone(),
    };
    let previous = store.query_refresh_record(&update).unwrap();
    store
        .update_query_refresh(&update, &previous, source("refreshed"), "b".repeat(64))
        .unwrap();
    let after_refresh = fs::read(&path).unwrap();
    req.config.x_axis = Some("category".into());
    req.config.chart_type = ChartType::Area;
    assert_eq!(store.update_query_chart_config(&req), Err(Error::Stale));
    assert_eq!(fs::read(&path).unwrap(), after_refresh);
}
#[test]
fn legacy_config_digest_and_run_only_update_are_stable() {
    let (_dir, path, store) = fixture(true);
    let guard = store.state.lock().unwrap();
    let mut row = guard.widgets[0].clone();
    row.chart_config_json = Some("{}".into());
    let cap = &guard.query_captures[0];
    assert_eq!(
        revision(&row, cap).unwrap(),
        Revision::from_host_revision(
            "ca69fe25c1b750f389ee34bfcad12fa5908305aa26b939b370fbdbad21b4fc04".into()
        )
    );
    drop(guard);
    let lease = proposal(&store, "widget").expected;
    let scope = store
        .query_run_scope("board", "widget", "flow-widget")
        .unwrap();
    let peer = store
        .query_run_scope("board", "neighbor", "flow-neighbor")
        .unwrap();
    use datazen_ui_api::NativeDashboardQueryViewState as View;
    let observe = |host: &FileDashboardStore,
                   scope: &datazen_ui_api::NativeDashboardQueryRunScope,
                   revision: &Revision| {
        host.query_view_state("board", "widget", "flow-widget", scope, revision)
    };
    assert_eq!(observe(&store, &scope, &lease), View::Ready);
    let original = fs::read(&path).unwrap();
    assert!(store.query_run_index(&scope).unwrap().is_empty());
    assert!(store.query_run_result(&scope, "execution-widget").is_err());
    assert_eq!(fs::read(&path).unwrap(), original);
    let request = NativeDashboardQueryRefresh {
        epoch: 1,
        board_id: "board".into(),
        widget_id: "widget".into(),
        workflow_id: "flow-widget".into(),
    };
    let previous = store.query_refresh_record(&request).unwrap();
    store
        .commit_query_failure(
            &request,
            &previous,
            "failed-1".into(),
            false,
            "a".repeat(64),
        )
        .unwrap();
    assert_eq!(proposal(&store, "widget").expected, lease);
    assert_eq!(observe(&store, &scope, &lease), View::SqlError);
    assert_eq!(observe(&store, &peer, &lease), View::Unknown);
    let before_stale = fs::read(&path).unwrap();
    assert!(store
        .update_query_refresh(&request, &previous, source("stale"), "a".repeat(64))
        .is_err());
    assert_eq!(fs::read(&path).unwrap(), before_stale);
    assert!(store.query_run_index(&peer).unwrap().is_empty());
    assert!(store.query_run_result(&peer, "failed-1").is_err());
    assert!(matches!(
        store.query_run_result(&scope, "failed-1").unwrap(),
        crate::dashboards::DashboardQueryRunResult::SqlError
    ));
    let before = store.query_refresh_record(&request).unwrap();
    store
        .update_query_refresh(&request, &before, source("new"), "a".repeat(64))
        .unwrap();
    assert_ne!(proposal(&store, "widget").expected, lease);
    let new_revision = proposal(&store, "widget").expected;
    assert_eq!(observe(&store, &scope, &new_revision), View::Ready);
    assert_eq!(observe(&store, &scope, &lease), View::Unknown);
    let good = store
        .query_refresh_record(&request)
        .unwrap()
        .displayed_source;
    for n in 0..50 {
        let before = store.query_refresh_record(&request).unwrap();
        store
            .commit_query_failure(
                &request,
                &before,
                format!("timeout-{n}"),
                true,
                "a".repeat(64),
            )
            .unwrap();
    }
    let restarted = FileDashboardStore::open(&path).unwrap();
    assert_eq!(observe(&restarted, &scope, &new_revision), View::Timeout);
    let index = restarted.query_run_index(&scope).unwrap();
    assert_eq!(index.len(), 50);
    assert_eq!(index[0].run_id, "timeout-49");
    assert!(restarted.query_run_result(&scope, "execution-new").is_err());
    assert_eq!(
        restarted
            .query_refresh_record(&request)
            .unwrap()
            .displayed_source,
        good
    );
    let mut doc: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let old: Value = serde_json::from_slice(&original).unwrap();
    for key in ["dashboards", "widgets", "workflow_captures"] {
        assert_eq!(doc[key], old[key]);
    }
    assert_eq!(doc["query_captures"][1], old["query_captures"][1]);
    doc["query_captures"][0]["incarnation"] = json!(uuid::Uuid::new_v4().to_string());
    doc["query_captures"][0]
        .as_object_mut()
        .unwrap()
        .remove("runs");
    fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
    let replaced = fs::read(&path).unwrap();
    assert_eq!(observe(&restarted, &scope, &new_revision), View::Unknown);
    assert!(restarted.query_run_index(&scope).is_err());
    let recreated = FileDashboardStore::open(&path).unwrap();
    assert!(recreated.query_run_index(&scope).is_err());
    let next = recreated
        .query_run_scope("board", "widget", "flow-widget")
        .unwrap();
    assert_ne!(next, scope);
    assert!(recreated.query_run_index(&next).unwrap().is_empty());
    assert_eq!(fs::read(&path).unwrap(), replaced);
}
