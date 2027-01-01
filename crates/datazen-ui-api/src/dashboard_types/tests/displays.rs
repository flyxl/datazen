use super::*;

#[test]
fn a_display_widget_round_trips_the_display_chart_extensions() {
    // The facade's own ruling in motion: chartConfig is the DISPLAY
    // ChartConfig, so the render-time timeDomain/timeTicks extensions
    // survive the facade's wire (they would be dropped by serde on
    // the way into the backend's storage).
    let widget = DashboardWidget {
        id: String::from("widget-1"),
        title: String::from("CPU"),
        workflow_id: String::from("wf-1"),
        view_mode: ViewMode::Chart,
        chart_config: Some(ChartConfig {
            chart_type: crate::chart_types::ChartType::Line,
            x_axis: Some(String::from("ts")),
            y_axes: vec![String::from("cpu")],
            group_by: None,
            aggregation: crate::chart_types::AggregationType::Avg,
            sort_by: crate::chart_types::ChartSortBy::None,
            show_legend: true,
            show_grid: true,
            show_values: false,
            color_scheme: String::from("default"),
            time_domain: Some((1_767_225_600_000.0, 1_767_225_660_000.0)),
            time_ticks: Some(vec![0.0, 30_000.0, 60_000.0]),
        }),
        layout: WidgetLayout {
            x: 0,
            y: 0,
            w: 6,
            h: 4,
        },
        refresh: RefreshPolicy {
            mode: RefreshMode::Interval,
            refresh_sec: Some(60),
        },
        alert: Some(AlertRule {
            metric: AlertMetric {
                kind: AlertMetricKind::Aggregation,
                column: String::from("v"),
                agg: Some(AlertMetricAgg::Avg),
            },
            op: AlertOperator::Gt,
            threshold: 0.9,
            cooldown_sec: 300,
            channels: vec![AlertChannel::App],
        }),
        enabled: true,
    };
    let wire = serde_json::json!({
        "id": "widget-1",
        "title": "CPU",
        "workflowId": "wf-1",
        "viewMode": "chart",
        "chartConfig": {
            "chartType": "line",
            "xAxis": "ts",
            "yAxes": ["cpu"],
            "groupBy": null,
            "aggregation": "avg",
            "sortBy": "none",
            "showLegend": true,
            "showGrid": true,
            "showValues": false,
            "colorScheme": "default",
            "timeDomain": [1767225600000.0, 1767225660000.0],
            "timeTicks": [0.0, 30000.0, 60000.0]
        },
        "layout": { "x": 0, "y": 0, "w": 6, "h": 4 },
        "refresh": { "mode": "interval", "refreshSec": 60 },
        "alert": {
            "metric": { "kind": "aggregation", "column": "v", "agg": "avg" },
            "op": ">",
            "threshold": 0.9,
            "cooldownSec": 300,
            "channels": ["app"]
        },
        "enabled": true
    });
    assert_eq!(encode(&widget), wire);
    let back: DashboardWidget = decode(wire);
    assert_eq!(back, widget);
    // The bare widget: no chartConfig, no alert — both keys absent,
    // in and out (the `?:` rule).
    let bare = DashboardWidget {
        id: String::from("widget-2"),
        title: String::from("Table"),
        workflow_id: String::from("wf-2"),
        view_mode: ViewMode::Table,
        chart_config: None,
        layout: WidgetLayout {
            x: 6,
            y: 0,
            w: 6,
            h: 8,
        },
        refresh: RefreshPolicy {
            mode: RefreshMode::Manual,
            refresh_sec: None,
        },
        alert: None,
        enabled: false,
    };
    let bare_wire = encode(&bare);
    assert!(bare_wire.get("chartConfig").is_none());
    assert!(bare_wire.get("alert").is_none());
    let bare_back: DashboardWidget = decode(bare_wire);
    assert_eq!(bare_back, bare);
}

#[test]
fn a_display_dashboard_round_trips_widgets_and_refresh_paused() {
    let dashboard = Dashboard {
        id: String::from("dash-1"),
        name: String::from("Ops"),
        created_at: String::from("2026-01-01T00:00:00Z"),
        updated_at: String::from("2026-02-01T00:00:00Z"),
        layout: DashboardLayout {
            cols: 12,
            row_height: 8,
        },
        widgets: vec![DashboardWidget {
            id: String::from("widget-1"),
            title: String::from("CPU"),
            workflow_id: String::from("wf-1"),
            view_mode: ViewMode::Chart,
            chart_config: Some(ChartConfig {
                time_domain: Some((0.0, 60_000.0)),
                ..ChartConfig::default()
            }),
            layout: WidgetLayout {
                x: 0,
                y: 0,
                w: 12,
                h: 4,
            },
            refresh: RefreshPolicy {
                mode: RefreshMode::OnOpen,
                refresh_sec: None,
            },
            alert: None,
            enabled: true,
        }],
        enabled: true,
        refresh_paused: Some(false),
    };
    let wire = encode(&dashboard);
    // refreshPaused is `?:` — Some(false) writes the key as false…
    assert_eq!(wire["refreshPaused"], false);
    // …and the widget's display extension rides along.
    assert_eq!(
        wire["widgets"][0]["chartConfig"]["timeDomain"],
        serde_json::json!([0.0, 60000.0])
    );
    let back: Dashboard = decode(wire);
    assert_eq!(back, dashboard);
    // The draft state: refreshPaused absent → None, in and out.
    let draft = Dashboard {
        refresh_paused: None,
        ..dashboard
    };
    let draft_wire = encode(&draft);
    assert!(draft_wire.get("refreshPaused").is_none());
    let draft_back: Dashboard = decode(draft_wire);
    assert_eq!(draft_back.refresh_paused, None);
}

#[test]
fn create_widget_params_round_trip_their_optional_legs() {
    let sql_params = CreateWidgetFromSqlParams {
        dashboard_id: String::from("dash-1"),
        connection_id: String::from("c1"),
        sql: String::from("select 1"),
        title: Some(String::from("One")),
        view_mode: ViewMode::Table,
        chart_config: Some(ChartConfig::default()),
    };
    let wire = serde_json::json!({
        "dashboardId": "dash-1",
        "connectionId": "c1",
        "sql": "select 1",
        "title": "One",
        "viewMode": "table",
        "chartConfig": {
            "chartType": "bar",
            "xAxis": null,
            "yAxes": [],
            "groupBy": null,
            "aggregation": "none",
            "sortBy": "none",
            "showLegend": true,
            "showGrid": true,
            "showValues": false,
            "colorScheme": "default"
        }
    });
    assert_eq!(encode(&sql_params), wire);
    let back: CreateWidgetFromSqlParams = decode(wire);
    assert_eq!(back, sql_params);

    // Minimal: title and chartConfig absent — the keys vanish.
    let minimal = CreateWidgetFromSqlParams {
        dashboard_id: String::from("dash-1"),
        connection_id: String::from("c1"),
        sql: String::from("select 1"),
        title: None,
        view_mode: ViewMode::Table,
        chart_config: None,
    };
    assert_eq!(
        encode(&minimal),
        serde_json::json!({
            "dashboardId": "dash-1",
            "connectionId": "c1",
            "sql": "select 1",
            "viewMode": "table"
        })
    );

    let workflow_params = CreateWidgetFromWorkflowParams {
        dashboard_id: String::from("dash-1"),
        workflow_id: String::from("wf-1"),
        title: None,
        view_mode: ViewMode::Chart,
        chart_config: None,
    };
    assert_eq!(
        encode(&workflow_params),
        serde_json::json!({
            "dashboardId": "dash-1",
            "workflowId": "wf-1",
            "viewMode": "chart"
        })
    );
    let back: CreateWidgetFromWorkflowParams = decode(
        serde_json::json!({ "dashboardId": "dash-1", "workflowId": "wf-1", "viewMode": "chart" }),
    );
    assert_eq!(back, workflow_params);

    let hidden_sql = UpdateHiddenWidgetSqlParams {
        workflow_id: String::from("wf-1"),
        connection_id: String::from("c1"),
        sql: String::from("select 2"),
    };
    assert_eq!(
        encode(&hidden_sql),
        serde_json::json!({
            "workflowId": "wf-1",
            "connectionId": "c1",
            "sql": "select 2"
        })
    );
    let hidden_back: UpdateHiddenWidgetSqlParams = decode(encode(&hidden_sql));
    assert_eq!(hidden_back, hidden_sql);
}

#[test]
fn a_create_widget_result_nests_the_display_shapes() {
    let result = CreateWidgetResult {
        dashboard: Dashboard {
            id: String::from("dash-1"),
            name: String::from("Ops"),
            created_at: String::from("2026-01-01T00:00:00Z"),
            updated_at: String::from("2026-02-01T00:00:00Z"),
            layout: DashboardLayout {
                cols: 12,
                row_height: 8,
            },
            widgets: Vec::new(),
            enabled: true,
            refresh_paused: None,
        },
        widget: DashboardWidget {
            id: String::from("widget-1"),
            title: String::from("CPU"),
            workflow_id: String::from("wf-1"),
            view_mode: ViewMode::Chart,
            chart_config: Some(ChartConfig {
                time_ticks: Some(vec![0.0, 1.0]),
                ..ChartConfig::default()
            }),
            layout: WidgetLayout {
                x: 0,
                y: 0,
                w: 6,
                h: 4,
            },
            refresh: RefreshPolicy {
                mode: RefreshMode::Manual,
                refresh_sec: None,
            },
            alert: None,
            enabled: true,
        },
    };
    let wire = encode(&result);
    assert_eq!(wire["dashboard"]["id"], "dash-1");
    assert_eq!(
        wire["widget"]["chartConfig"]["timeTicks"],
        serde_json::json!([0.0, 1.0])
    );
    let back: CreateWidgetResult = decode(wire);
    assert_eq!(back, result);
}

#[test]
fn widget_runs_round_trip_their_opaque_and_optional_legs() {
    let run = WidgetRun {
        id: String::from("run-1"),
        dashboard_id: String::from("dash-1"),
        widget_id: String::from("widget-1"),
        workflow_id: String::from("wf-1"),
        started_at: String::from("2026-02-03T04:05:06Z"),
        finished_at: String::from("2026-02-03T04:05:07Z"),
        status: WidgetRunStatus::Ok,
        error: None,
        row_count: 4_294_967_295,
        columns: vec![String::from("id"), String::from("v")],
        rows: vec![
            vec![serde_json::json!(1), serde_json::json!("a")],
            vec![serde_json::Value::Null, serde_json::json!({"nested": true})],
        ],
        alert_fired: Some(true),
        alert_value: Some(1.5),
    };
    let wire = serde_json::json!({
        "id": "run-1",
        "dashboardId": "dash-1",
        "widgetId": "widget-1",
        "workflowId": "wf-1",
        "startedAt": "2026-02-03T04:05:06Z",
        "finishedAt": "2026-02-03T04:05:07Z",
        "status": "ok",
        "rowCount": 4294967295u64,
        "columns": ["id", "v"],
        "rows": [[1, "a"], [null, { "nested": true }]],
        "alertFired": true,
        "alertValue": 1.5
    });
    assert_eq!(encode(&run), wire);
    let back: WidgetRun = decode(wire);
    assert_eq!(back, run);

    // The error run: `error` present; the alert legs absent.
    let errored: WidgetRun = decode(serde_json::json!({
        "id": "run-2",
        "dashboardId": "dash-1",
        "widgetId": "widget-1",
        "workflowId": "wf-1",
        "startedAt": "2026-02-03T04:05:06Z",
        "finishedAt": "2026-02-03T04:05:09Z",
        "status": "error",
        "error": "boom",
        "rowCount": 0,
        "columns": [],
        "rows": []
    }));
    assert_eq!(errored.error, Some(String::from("boom")));
    assert_eq!(errored.alert_fired, None);
    assert_eq!(errored.alert_value, None);
    let errored_wire = encode(&errored);
    assert!(errored_wire.get("alertFired").is_none());
    assert!(errored_wire.get("alertValue").is_none());

    // The run history index: alertFired is the only optional leg.
    let entry = RunIndexEntry {
        id: String::from("run-2"),
        started_at: String::from("2026-02-03T04:05:06Z"),
        status: WidgetRunStatus::Timeout,
        alert_fired: None,
    };
    assert_eq!(
        encode(&entry),
        serde_json::json!({
            "id": "run-2",
            "startedAt": "2026-02-03T04:05:06Z",
            "status": "timeout"
        })
    );

    // The workflow-delete gate's read: five required strings.
    let reference = DashboardWorkflowRef {
        workflow_id: String::from("wf-1"),
        dashboard_id: String::from("dash-1"),
        widget_id: String::from("widget-1"),
        dashboard_name: String::from("Ops"),
        widget_title: String::from("CPU"),
    };
    assert_eq!(
        encode(&reference),
        serde_json::json!({
            "workflowId": "wf-1",
            "dashboardId": "dash-1",
            "widgetId": "widget-1",
            "dashboardName": "Ops",
            "widgetTitle": "CPU"
        })
    );
}
