use super::*;
use serde_json::{json, Value};

#[test]
fn exact_geometry_and_workflow_reference_wire_is_stable() {
    let layout: DashboardLayout =
        serde_json::from_str(r#"{"cols":12,"rowHeight":60}"#).expect("layout");
    assert_eq!(serde_json::to_string(&layout).expect("layout"), r#"{"cols":12,"rowHeight":60}"#);
    let widget: WidgetLayout =
        serde_json::from_str(r#"{"x":1,"y":2,"w":6,"h":4}"#).expect("widget");
    assert_eq!(serde_json::to_string(&widget).expect("widget"), r#"{"x":1,"y":2,"w":6,"h":4}"#);
    assert_eq!(WidgetLayout::default(), WidgetLayout { x: 0, y: 0, w: 0, h: 0 });
    assert!(serde_json::from_str::<DashboardLayout>(r#"{"cols":12}"#).is_err());
    assert!(serde_json::from_str::<WidgetLayout>(r#"{"x":-1,"y":2,"w":6,"h":4}"#).is_err());

    let reference = r#"{"workflowId":"flow","dashboardId":"board","widgetId":"card","dashboardName":"Board","widgetTitle":"Card"}"#;
    let value: DashboardWorkflowRef = serde_json::from_str(reference).expect("reference");
    assert_eq!(serde_json::to_string(&value).expect("reference"), reference);
}

#[test]
fn recorded_cells_and_optional_fields_keep_the_persisted_wire() {
    let base = json!({
        "id":"run","dashboardId":"board","widgetId":"card","workflowId":"flow",
        "startedAt":"start","finishedAt":"finish","status":"ok","rowCount":1,
        "columns":["scalar","text","null","json"],
        "rows":[[9223372036854775807_i64,"试验🔢",null,{"nested":true}]]
    });
    let result: WidgetRun = serde_json::from_value(base.clone()).expect("retained result");
    assert_eq!(result.rows[0][0].as_i64(), Some(i64::MAX));
    assert_eq!(result.rows[0][1], "试验🔢");
    assert_eq!(result.rows[0][2], Value::Null);
    assert_eq!(serde_json::to_value(&result).expect("retained result"), base);

    let mut explicit_null = base.clone();
    for key in ["error", "alertFired", "alertValue"] {
        explicit_null[key] = Value::Null;
    }
    let nulls: WidgetRun = serde_json::from_value(explicit_null).expect("nullable legacy result");
    assert_eq!(serde_json::to_value(nulls).expect("normalized nulls"), base);

    let mut optional = base.clone();
    optional["status"] = json!("error");
    optional["error"] = json!("fixture");
    optional["alertFired"] = json!(false);
    optional["alertValue"] = json!(3.5);
    let failed: WidgetRun = serde_json::from_value(optional.clone()).expect("failed result");
    assert_eq!(serde_json::to_value(failed).expect("failed result"), optional);

    for key in ["id", "dashboardId", "widgetId", "workflowId", "status", "columns", "rows", "rowCount"] {
        let mut malformed = base.clone();
        malformed.as_object_mut().expect("object").remove(key);
        assert!(serde_json::from_value::<WidgetRun>(malformed).is_err(), "missing {key} was accepted");
    }
}

#[test]
fn metadata_index_and_status_literals_remain_strict() {
    for (status, spelling) in [
        (WidgetRunStatus::Ok, "ok"),
        (WidgetRunStatus::Error, "error"),
        (WidgetRunStatus::Timeout, "timeout"),
    ] {
        assert_eq!(status.as_str(), spelling);
        assert_eq!(WidgetRunStatus::from_str(spelling), status);
        assert_eq!(serde_json::to_value(status).expect("status"), spelling);
        let base = json!({"id":"run","startedAt":"start","status":spelling});
        let index: RunIndexEntry = serde_json::from_value(base.clone()).expect("index");
        assert_eq!(serde_json::to_value(index).expect("index"), base);
        let mut fired = base.clone();
        fired["alertFired"] = json!(false);
        assert_eq!(
            serde_json::to_value(serde_json::from_value::<RunIndexEntry>(fired.clone()).expect("false alert")).expect("index"),
            fired
        );
    }
    for bad in ["OK", "unknown", "failed", "running"] {
        assert_eq!(WidgetRunStatus::from_str(bad), WidgetRunStatus::Error);
        assert!(serde_json::from_value::<WidgetRunStatus>(json!(bad)).is_err());
    }
}

#[test]
fn refresh_config_wire_and_normalization_preserve_unknown_and_missing_values() {
    for (mode, spelling) in [
        (RefreshMode::Manual, "manual"),
        (RefreshMode::OnOpen, "onOpen"),
        (RefreshMode::Interval, "interval"),
    ] {
        assert_eq!(parse_refresh_mode(spelling), Some(mode));
        assert_eq!(RefreshMode::from_str(spelling), mode);
        assert_eq!(serde_json::to_value(mode).unwrap(), spelling);
        for sec in [
            None,
            Some(0),
            Some(29),
            Some(30),
            Some(59),
            Some(60),
            Some(u32::MAX),
        ] {
            let mut policy = RefreshPolicy {
                mode,
                refresh_sec: sec,
            };
            let mut expected = json!({"mode": spelling});
            if let Some(sec) = sec {
                expected["refreshSec"] = json!(sec);
            }
            assert_eq!(serde_json::to_value(policy).unwrap(), expected);
            let interval = if mode == RefreshMode::Interval {
                Some(sec.unwrap_or(30).max(30))
            } else {
                None
            };
            assert_eq!(policy.interval_secs(), interval);
            policy.normalize();
            assert_eq!(policy.refresh_sec, interval);
        }
    }
    let raw: RefreshPolicy =
        serde_json::from_value(json!({"mode":"interval","refreshSec":null})).unwrap();
    assert_eq!(raw.refresh_sec, None);
    assert_eq!(
        serde_json::to_value(raw).unwrap(),
        json!({"mode":"interval"})
    );
    assert!(serde_json::from_value::<RefreshPolicy>(json!({"refreshSec":30})).is_err());
    for spelling in ["", "onopen", "Interval", " interval"] {
        assert_eq!(parse_refresh_mode(spelling), None);
        assert_eq!(RefreshMode::from_str(spelling), RefreshMode::Manual);
        assert!(serde_json::from_value::<RefreshMode>(json!(spelling)).is_err());
    }
    for spelling in ["", "TABLE", " chart"] {
        assert_eq!(parse_view_mode(spelling), None);
        assert_eq!(ViewMode::from_str(spelling), ViewMode::Chart);
        assert!(serde_json::from_value::<ViewMode>(json!(spelling)).is_err());
    }
}
