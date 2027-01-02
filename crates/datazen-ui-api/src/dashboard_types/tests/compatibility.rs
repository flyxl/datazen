use super::*;


#[test]
fn view_modes_keep_the_react_literals() {
    let table = [(ViewMode::Chart, "chart"), (ViewMode::Table, "table")];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
        let parsed: ViewMode = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
}

#[test]
fn refresh_modes_keep_the_react_literals() {
    let table = [
        (RefreshMode::Manual, "manual"),
        (RefreshMode::OnOpen, "onOpen"),
        (RefreshMode::Interval, "interval"),
    ];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
        let parsed: RefreshMode = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
}

#[test]
fn widget_run_statuses_keep_the_react_literals() {
    let table = [
        (WidgetRunStatus::Ok, "ok"),
        (WidgetRunStatus::Error, "error"),
        (WidgetRunStatus::Timeout, "timeout"),
    ];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
        let parsed: WidgetRunStatus = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
}

#[test]
fn alert_metric_kinds_keep_the_react_literals() {
    let table = [
        (AlertMetricKind::Column, "column"),
        (AlertMetricKind::Aggregation, "aggregation"),
    ];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
        let parsed: AlertMetricKind = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
}

#[test]
fn alert_metric_aggs_keep_the_react_literals() {
    let table = [
        (AlertMetricAgg::Last, "last"),
        (AlertMetricAgg::Max, "max"),
        (AlertMetricAgg::Min, "min"),
        (AlertMetricAgg::Avg, "avg"),
        (AlertMetricAgg::Sum, "sum"),
    ];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
        let parsed: AlertMetricAgg = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
}

#[test]
fn alert_operators_keep_the_react_literals() {
    let table = [
        (AlertOperator::Gt, ">"),
        (AlertOperator::Gte, ">="),
        (AlertOperator::Lt, "<"),
        (AlertOperator::Lte, "<="),
        (AlertOperator::Eq, "=="),
        (AlertOperator::Ne, "!="),
    ];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
        let parsed: AlertOperator = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
}

#[test]
fn alert_channels_pin_the_react_literals_and_the_legacy_alias() {
    let table = [
        (AlertChannel::App, "app"),
        (AlertChannel::Webhook, "webhook"),
        (AlertChannel::Email, "email"),
    ];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
        let parsed: AlertChannel = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
    let legacy: AlertChannel = decode(serde_json::json!(concat!("desk", "top")));
    assert_eq!(legacy, AlertChannel::App);
    assert_eq!(encode(&legacy), serde_json::json!("app"));
    assert!(serde_json::from_value::<AlertChannel>(serde_json::json!("carrier-pigeon")).is_err());
}

#[test]
fn required_keys_stay_required_on_the_dashboard_wire() {
    assert!(
        serde_json::from_value::<AlertRule>(serde_json::json!({
            "metric": { "kind": "column", "column": "v" },
            "op": ">",
            "threshold": 1.0,
            "channels": []
        }))
        .is_err(),
        "cooldownSec is required"
    );
    assert!(
        serde_json::from_value::<RefreshPolicy>(serde_json::json!({})).is_err(),
        "mode is required"
    );
    assert!(
        serde_json::from_value::<Dashboard>(serde_json::json!({
            "id": "dash-1",
            "name": "Ops",
            "createdAt": "2026-01-01T00:00:00Z",
            "updatedAt": "2026-01-01T00:00:00Z",
            "widgets": [],
            "enabled": true
        }))
        .is_err(),
        "layout is required"
    );
    assert!(
        serde_json::from_value::<WidgetRun>(serde_json::json!({
            "id": "run-1",
            "dashboardId": "dash-1",
            "widgetId": "widget-1",
            "workflowId": "wf-1",
            "startedAt": "2026-02-03T04:05:06Z",
            "finishedAt": "2026-02-03T04:05:07Z",
            "status": "ok",
            "columns": [],
            "rows": []
        }))
        .is_err(),
        "rowCount is required"
    );
    assert!(
        serde_json::from_value::<MonitorGrant>(serde_json::json!({
            "id": "grant-1",
            "dashboardId": "dash-1",
            "widgetId": "widget-1",
            "workflowId": "wf-1",
            "workflowRevision": "r",
            "organizationId": "org-1",
            "servicePrincipal": "sp-1",
            "approvedBy": "user-1",
            "scopes": [],
            "actions": [],
            "readOnly": true,
            "expiresAt": "2027-01-02T03:04:05Z",
            "revocationVersion": 1
        }))
        .is_err(),
        "revoked is required"
    );
    assert!(
        serde_json::from_value::<NamespaceTarget>(serde_json::json!({
            "database": null,
            "catalog": null,
            "schema": null
        }))
        .is_err(),
        "path is required"
    );
    assert!(
        serde_json::from_value::<ExecutionTarget>(serde_json::json!({
            "namespace": {
                "database": null,
                "catalog": null,
                "schema": null,
                "path": []
            },
            "object": null
        }))
        .is_err(),
        "connectionId is required"
    );
    assert!(
        serde_json::from_value::<MonitorSettings>(serde_json::json!({
            "closeToTray": true,
            "maxConcurrentQueries": 2,
            "exportIncludeDashboardRuns": true,
            "runRetentionCount": 200,
            "runRetentionDays": 30
        }))
        .is_err(),
        "trayEnabled is required"
    );
    assert!(
        serde_json::from_value::<RefreshPolicy>(serde_json::json!({ "mode": "manual" })).is_ok()
    );
}

#[test]
fn the_dashboard_vocabulary_is_reexported_at_the_crate_root() {
    fn resolves<T>() {}
    resolves::<crate::AlertChannel>();
    resolves::<crate::AlertMetric>();
    resolves::<crate::AlertMetricAgg>();
    resolves::<crate::AlertMetricKind>();
    resolves::<crate::AlertOperator>();
    resolves::<crate::AlertRule>();
    resolves::<crate::CreateWidgetFromSqlParams>();
    resolves::<crate::CreateWidgetFromWorkflowParams>();
    resolves::<crate::CreateWidgetResult>();
    resolves::<crate::Dashboard>();
    resolves::<crate::DashboardLayout>();
    resolves::<crate::DashboardWorkflowRef>();
    resolves::<crate::MonitorEmailSettings>();
    resolves::<crate::MonitorGrant>();
    resolves::<crate::MonitorScheduleGrantSummary>();
    resolves::<crate::MonitorSettings>();
    resolves::<crate::MonitorScope>();
    resolves::<crate::RefreshMode>();
    resolves::<crate::RefreshPolicy>();
    resolves::<crate::RunIndexEntry>();
    resolves::<crate::UpdateHiddenWidgetSqlParams>();
    resolves::<crate::ViewMode>();
    resolves::<crate::WidgetLayout>();
    resolves::<crate::WidgetRun>();
    resolves::<crate::WidgetRunStatus>();
    resolves::<crate::dashboard_types::DashboardWidget>();
    resolves::<crate::dashboard_types::ExecutionTarget>();
    resolves::<crate::dashboard_types::NamespaceTarget>();
    resolves::<crate::dashboard_types::ObjectTarget>();
    let policy: crate::RefreshPolicy =
        decode(serde_json::json!({ "mode": "interval", "refreshSec": 60 }));
    assert_eq!(policy.mode, crate::RefreshMode::Interval);
    assert_eq!(policy.refresh_sec, Some(60));

    let stub = crate::DashboardWidget {
        id: 7,
        title: String::from("Host Widget"),
        kind: String::from("bar"),
    };
    assert_eq!(stub.id, 7);
    let display: crate::dashboard_types::DashboardWidget = decode(serde_json::json!({
        "id": "widget-1",
        "title": "CPU",
        "workflowId": "wf-1",
        "viewMode": "chart",
        "layout": { "x": 0, "y": 0, "w": 6, "h": 4 },
        "refresh": { "mode": "manual" },
        "enabled": true
    }));
    assert_eq!(display.id, "widget-1");
    assert_eq!(display.chart_config, None);
}

#[test]
fn the_literal_unions_are_closed() {
    for unknown in ["grid", "Chart", "graph"] {
        let rejected = serde_json::from_value::<ViewMode>(serde_json::json!(unknown));
        assert!(rejected.is_err(), "ViewMode rejected {unknown:?}");
    }
    for unknown in ["onopen", "Manual", "open"] {
        let rejected = serde_json::from_value::<RefreshMode>(serde_json::json!(unknown));
        assert!(rejected.is_err(), "RefreshMode rejected {unknown:?}");
    }
    for unknown in ["failed", "Ok", "timedout"] {
        let rejected = serde_json::from_value::<WidgetRunStatus>(serde_json::json!(unknown));
        assert!(rejected.is_err(), "WidgetRunStatus rejected {unknown:?}");
    }
    for unknown in ["Column", "metric"] {
        let rejected = serde_json::from_value::<AlertMetricKind>(serde_json::json!(unknown));
        assert!(rejected.is_err(), "AlertMetricKind rejected {unknown:?}");
    }
    for unknown in ["average", "mean", "Last"] {
        let rejected = serde_json::from_value::<AlertMetricAgg>(serde_json::json!(unknown));
        assert!(rejected.is_err(), "AlertMetricAgg rejected {unknown:?}");
    }
    for unknown in [">>", "=<", "!=="] {
        let rejected = serde_json::from_value::<AlertOperator>(serde_json::json!(unknown));
        assert!(rejected.is_err(), "AlertOperator rejected {unknown:?}");
    }
}

#[test]
fn wire_widths_follow_the_native_twin() {
    let layout: WidgetLayout = decode(serde_json::json!({
        "x": 4294967295u64, "y": 65536, "w": 300, "h": 1
    }));
    assert_eq!(layout.x, u32::MAX);
    assert_eq!(layout.y, 65_536);
    assert_eq!(encode(&layout)["x"], serde_json::json!(4294967295u64));
    let grid: DashboardLayout = decode(serde_json::json!({
        "cols": 4294967295u64, "rowHeight": 65536
    }));
    assert_eq!(grid.cols, u32::MAX);
    assert_eq!(grid.row_height, 65_536);
    let rule: AlertRule = decode(serde_json::json!({
        "metric": { "kind": "column", "column": "v" },
        "op": ">",
        "threshold": 1.0,
        "cooldownSec": 4294967295u64,
        "channels": []
    }));
    assert_eq!(rule.cooldown_sec, u32::MAX);
    let policy: RefreshPolicy =
        decode(serde_json::json!({ "mode": "interval", "refreshSec": 4294967295u64 }));
    assert_eq!(policy.refresh_sec, Some(u32::MAX));
    assert!(
        serde_json::from_value::<RefreshPolicy>(serde_json::json!({
            "mode": "interval", "refreshSec": 4294967296u64
        }))
        .is_err(),
        "refreshSec is a u32 field"
    );
    let settings: MonitorSettings = decode(serde_json::json!({
        "trayEnabled": true,
        "closeToTray": false,
        "maxConcurrentQueries": 300,
        "exportIncludeDashboardRuns": true,
        "runRetentionCount": 4294967295u64,
        "runRetentionDays": 65536
    }));
    assert_eq!(settings.max_concurrent_queries, 300);
    assert_eq!(settings.run_retention_count, u32::MAX);
    assert_eq!(settings.run_retention_days, 65_536);
    let grant: MonitorGrant = decode(serde_json::json!({
        "id": "grant-2",
        "dashboardId": "dash-1",
        "widgetId": "widget-1",
        "workflowId": "wf-1",
        "workflowRevision": "r",
        "organizationId": "org-1",
        "servicePrincipal": "sp-1",
        "approvedBy": "user-1",
        "scopes": [],
        "actions": [],
        "readOnly": true,
        "expiresAt": "2027-01-02T03:04:05Z",
        "revocationVersion": 4294967296u64,
        "revoked": false
    }));
    assert_eq!(grant.revocation_version, u32::MAX as u64 + 1);
    assert_eq!(
        encode(&grant)["revocationVersion"],
        serde_json::json!(4294967296u64)
    );
}

#[test]
fn the_runtime_constants_and_helpers_reexport_at_the_crate_root() {
    assert_eq!(crate::MIN_REFRESH_SEC, 30);
    assert_eq!(crate::REFRESH_WARN_BELOW_SEC, 60);
    assert_eq!(crate::clamp_refresh_sec(29), 30);
    assert_eq!(crate::clamp_refresh_sec(120), 120);
    assert_eq!(crate::DEFAULT_REFRESH.mode, crate::RefreshMode::Manual);
    assert_eq!(
        encode(&crate::DEFAULT_REFRESH),
        serde_json::json!({ "mode": "manual" })
    );
    let normalized = crate::normalize_refresh_policy(crate::RefreshPolicy {
        mode: crate::RefreshMode::Interval,
        refresh_sec: None,
    });
    assert_eq!(normalized.refresh_sec, Some(crate::MIN_REFRESH_SEC));
    assert!(crate::should_warn_refresh_sec(crate::RefreshPolicy {
        mode: crate::RefreshMode::Interval,
        refresh_sec: Some(59),
    }));
    assert_eq!(crate::DEFAULT_MONITOR_SETTINGS.max_concurrent_queries, 2);
    assert_eq!(crate::DEFAULT_MONITOR_SETTINGS.run_retention_days, 30);
}
