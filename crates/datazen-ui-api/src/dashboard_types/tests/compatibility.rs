use super::*;

// ── audit pins (T159) ──
//
// The port's own pins caught 15 of the audit's 24 mutations. The nine
// survivors were all silent:
//
// - widening `ViewMode` with a third variant (`Grid`, wire "grid") left
//   every table green — the literal tables pin that the React members
//   exist, not that nothing else does, so the closedness TS guarantees
//   at compile time had no runtime pin here (T090 closed the same gap
//   for the chart vocabulary the same way);
// - narrowing five `u32`/`u64` fields (`WidgetLayout`'s cells to u8,
//   `DashboardLayout`'s to u16, `cooldownSec` to u16,
//   `revocationVersion` to u32, `runRetentionCount` to u8) and widening
//   `refreshSec` to u64 left 448 tests green — every width witness in
//   the round-trip pins used small human-scale values, so the widths
//   the native twin fixes (and the module docs promise) were unpinned;
// - dropping the *value* half of lib.rs's re-export list
//   (`clamp_refresh_sec`, `DEFAULT_REFRESH`) kept tests and all three
//   crates checking — the resolves-style root pin sees types only, and
//   no downstream crate consumes the constants yet.
//
// The additional compatibility pins close those: near-miss literal rejections for
// every closed union, wire-level width witnesses, and a root pin that
// *uses* the re-exported values and functions through `crate::` paths.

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
    // The pre-D6 wire spelling of `app` deserializes (mapped, never
    // re-serialized) — persisted rules survive the rename, the same
    // one-way leniency the native twin implements.
    let legacy: AlertChannel = decode(serde_json::json!(concat!("desk", "top")));
    assert_eq!(legacy, AlertChannel::App);
    assert_eq!(encode(&legacy), serde_json::json!("app"));
    // Unknown channels are rejected — the set is closed.
    assert!(serde_json::from_value::<AlertChannel>(serde_json::json!("carrier-pigeon")).is_err());
}

#[test]
fn required_keys_stay_required_on_the_dashboard_wire() {
    // A field React declares without `?` must not grow a serde
    // default: TS's required marker is a wire contract (the same pin
    // `connection_types`' audit round added). The native twin's
    // cooldown-300 default is a storage leniency, not this facade's.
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
    // And the optional legs stay optional (decode succeeds without
    // them) — pinned by the round-trip tests above; one explicit
    // witness here keeps the pair honest.
    assert!(
        serde_json::from_value::<RefreshPolicy>(serde_json::json!({ "mode": "manual" })).is_ok()
    );
}

#[test]
fn the_dashboard_vocabulary_is_reexported_at_the_crate_root() {
    // `crate::` paths only — a dropped root re-export stops this file
    // from compiling instead of silently shrinking the facade (the
    // same pin style as `chart_types`'/`connection_types`').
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
    // The names the root cannot carry (see the module docs'
    // mounting note) stay reachable through the module path —
    // `pub mod` is what buys them that path.
    resolves::<crate::dashboard_types::DashboardWidget>();
    resolves::<crate::dashboard_types::ExecutionTarget>();
    resolves::<crate::dashboard_types::NamespaceTarget>();
    resolves::<crate::dashboard_types::ObjectTarget>();
    // …and one live decode through the root path keeps the pin honest.
    let policy: crate::RefreshPolicy =
        decode(serde_json::json!({ "mode": "interval", "refreshSec": 60 }));
    assert_eq!(policy.mode, crate::RefreshMode::Interval);
    assert_eq!(policy.refresh_sec, Some(60));

    // The root `DashboardWidget` is still the N13 workspace stub
    // (`id: u64, title, kind`), NOT this facade type: constructing it
    // with the stub's fields compiles only against the stub, which
    // pins the name split until the stub retires.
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
    // TS's closed string-literal unions are compile-time contracts;
    // the runtime mirror is serde refusing a non-member literal. The
    // near-misses below are all spellings a widened enum would gladly
    // accept — `grid` in the audit's surviving mutant would have
    // decoded as a third view mode.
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
    // AlertChannel's closed set is already pinned: the
    // "carrier-pigeon" reject in the literal table test above.
}

#[test]
fn wire_widths_follow_the_native_twin() {
    // Grid cells, seconds and counts are the native twin's `u32`;
    // revisions are `u64`; the SMTP port is `u16` (its 65536 reject is
    // pinned in the monitor-settings round trip above). Each witness
    // below rides the wire at a value only the twin's width carries,
    // so narrowing (or silently widening) a field fails here, not in
    // production.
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
    // A cooldown pinned at the wire's u32 ceiling.
    let rule: AlertRule = decode(serde_json::json!({
        "metric": { "kind": "column", "column": "v" },
        "op": ">",
        "threshold": 1.0,
        "cooldownSec": 4294967295u64,
        "channels": []
    }));
    assert_eq!(rule.cooldown_sec, u32::MAX);
    // refreshSec tops out at u32: the ceiling decodes, u32::MAX + 1
    // does not (a field silently widened to u64 would accept both).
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
    // Retention counts and concurrency are u32 at their ceilings.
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
    // Revisions are u64: revocationVersion past u32::MAX rides the
    // wire both ways (configRevision's 2^33 witness already rides the
    // grant round trip above).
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
    // The four consts and three helpers ride the crate root alongside
    // the types — a resolves-style pin sees types only, so these are
    // pinned by *using* them through `crate::` paths: a dropped root
    // re-export stops this file from compiling instead of silently
    // shrinking the facade.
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
