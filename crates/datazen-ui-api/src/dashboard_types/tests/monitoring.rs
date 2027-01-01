use super::*;

#[test]
fn refresh_policies_round_trip_their_optional_seconds_leg() {
    // interval with a seconds leg: the key rides the wire.
    let interval = RefreshPolicy {
        mode: RefreshMode::Interval,
        refresh_sec: Some(60),
    };
    assert_eq!(
        encode(&interval),
        serde_json::json!({ "mode": "interval", "refreshSec": 60 })
    );
    let back: RefreshPolicy = decode(encode(&interval));
    assert_eq!(back, interval);
    // A seconds-free policy (manual/onOpen, or a draft): the key is
    // absent, in and out.
    let bare = RefreshPolicy {
        mode: RefreshMode::OnOpen,
        refresh_sec: None,
    };
    assert_eq!(encode(&bare), serde_json::json!({ "mode": "onOpen" }));
    let bare_back: RefreshPolicy = decode(serde_json::json!({ "mode": "onOpen" }));
    assert_eq!(bare_back, bare);
    // A day-long interval decodes (the u32 width in motion).
    let day: RefreshPolicy =
        decode(serde_json::json!({ "mode": "interval", "refreshSec": 86_400 }));
    assert_eq!(day.refresh_sec, Some(86_400));
}

#[test]
fn alert_rules_round_trip_their_nested_metric() {
    let rule = AlertRule {
        metric: AlertMetric {
            kind: AlertMetricKind::Aggregation,
            column: String::from("v"),
            agg: Some(AlertMetricAgg::Avg),
        },
        op: AlertOperator::Gte,
        threshold: 0.75,
        cooldown_sec: 300,
        channels: vec![
            AlertChannel::App,
            AlertChannel::Webhook,
            AlertChannel::Email,
        ],
    };
    let wire = serde_json::json!({
        "metric": { "kind": "aggregation", "column": "v", "agg": "avg" },
        "op": ">=",
        "threshold": 0.75,
        "cooldownSec": 300,
        "channels": ["app", "webhook", "email"]
    });
    assert_eq!(encode(&rule), wire);
    let back: AlertRule = decode(wire);
    assert_eq!(back, rule);
    // A column-metric without the agg leg: absent stays absent.
    let column_metric = AlertMetric {
        kind: AlertMetricKind::Column,
        column: String::from("status"),
        agg: None,
    };
    assert_eq!(
        encode(&column_metric),
        serde_json::json!({ "kind": "column", "column": "status" })
    );
}

#[test]
fn monitor_grants_round_trip_their_scopes_and_targets() {
    let grant = MonitorGrant {
        id: String::from("grant-1"),
        dashboard_id: String::from("dash-1"),
        widget_id: String::from("widget-1"),
        workflow_id: String::from("wf-1"),
        workflow_revision: String::from(
            "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
        ),
        organization_id: String::from("org-1"),
        service_principal: String::from("sp-1"),
        approved_by: String::from("user-1"),
        scopes: vec![MonitorScope {
            target: ExecutionTarget {
                connection_id: String::from("c1"),
                namespace: NamespaceTarget {
                    database: None,
                    catalog: None,
                    schema: Some(String::from("public")),
                    path: Vec::new(),
                },
                object: Some(ObjectTarget {
                    kind: String::from("table"),
                    name: String::from("users"),
                    signature: Some(String::from("table|view")),
                }),
            },
            config_revision: 8_589_934_592,
            command: String::from("query"),
        }],
        actions: vec![String::from("connect"), String::from("query")],
        read_only: true,
        expires_at: String::from("2027-01-02T03:04:05Z"),
        revocation_version: 1,
        revoked: false,
    };
    let wire = serde_json::json!({
        "id": "grant-1",
        "dashboardId": "dash-1",
        "widgetId": "widget-1",
        "workflowId": "wf-1",
        "workflowRevision": "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
        "organizationId": "org-1",
        "servicePrincipal": "sp-1",
        "approvedBy": "user-1",
        "scopes": [{
            "target": {
                "connectionId": "c1",
                "namespace": {
                    "database": null,
                    "catalog": null,
                    "schema": "public",
                    "path": []
                },
                "object": {
                    "kind": "table",
                    "name": "users",
                    "signature": "table|view"
                }
            },
            "configRevision": 8589934592u64,
            "command": "query"
        }],
        "actions": ["connect", "query"],
        "readOnly": true,
        "expiresAt": "2027-01-02T03:04:05Z",
        "revocationVersion": 1,
        "revoked": false
    });
    assert_eq!(encode(&grant), wire);
    let back: MonitorGrant = decode(wire.clone());
    assert_eq!(back, grant);
    // The namespace layers are required-but-nullable: explicit nulls
    // in and out, keys present.
    assert_eq!(
        wire["scopes"][0]["target"]["namespace"]["database"],
        serde_json::Value::Null
    );
    // The legacy alias reads the same shape (it *is* the same type).
    let summary: MonitorScheduleGrantSummary = decode(encode(&grant));
    assert_eq!(summary.id, grant.id);
    assert_eq!(summary.expires_at, grant.expires_at);
    assert_eq!(summary.revoked, grant.revoked);
    assert_eq!(summary.workflow_revision, grant.workflow_revision);

    // An object-free target: `object: null` — explicit null, key
    // present (the required-but-nullable rule).
    let bare_target = ExecutionTarget {
        connection_id: String::from("c2"),
        namespace: NamespaceTarget {
            database: Some(String::from("app")),
            catalog: None,
            schema: None,
            path: vec![String::from("p1")],
        },
        object: None,
    };
    assert_eq!(
        encode(&bare_target),
        serde_json::json!({
            "connectionId": "c2",
            "namespace": {
                "database": "app",
                "catalog": null,
                "schema": null,
                "path": ["p1"]
            },
            "object": null
        })
    );
    // An undetermined signature: `signature: null`, key present.
    let undetermined = ObjectTarget {
        kind: String::from("view"),
        name: String::from("v1"),
        signature: None,
    };
    assert_eq!(
        encode(&undetermined),
        serde_json::json!({ "kind": "view", "name": "v1", "signature": null })
    );
}

#[test]
fn monitor_settings_round_trip_their_optional_legs() {
    let settings = MonitorSettings {
        tray_enabled: true,
        close_to_tray: false,
        default_webhook_url: Some(String::from("https://hooks.example.com/xyz")),
        email: Some(MonitorEmailSettings {
            enabled: Some(true),
            host: Some(String::from("smtp.example.com")),
            port: Some(465),
            username: Some(String::from("u")),
            password: Some(String::from("p")),
            from: Some(String::from("datazen@example.com")),
            to: Some(vec![
                String::from("a@example.com"),
                String::from("b@example.com"),
            ]),
        }),
        max_concurrent_queries: 4,
        export_include_dashboard_runs: true,
        run_retention_count: 200,
        run_retention_days: 30,
    };
    let wire = serde_json::json!({
        "trayEnabled": true,
        "closeToTray": false,
        "defaultWebhookUrl": "https://hooks.example.com/xyz",
        "email": {
            "enabled": true,
            "host": "smtp.example.com",
            "port": 465,
            "username": "u",
            "password": "p",
            "from": "datazen@example.com",
            "to": ["a@example.com", "b@example.com"]
        },
        "maxConcurrentQueries": 4,
        "exportIncludeDashboardRuns": true,
        "runRetentionCount": 200,
        "runRetentionDays": 30
    });
    assert_eq!(encode(&settings), wire);
    let back: MonitorSettings = decode(wire);
    assert_eq!(back, settings);
    // Minimal: every optional leg absent, in and out.
    let minimal = MonitorSettings {
        tray_enabled: true,
        close_to_tray: true,
        default_webhook_url: None,
        email: None,
        max_concurrent_queries: 2,
        export_include_dashboard_runs: true,
        run_retention_count: 200,
        run_retention_days: 30,
    };
    assert_eq!(
        encode(&minimal),
        serde_json::json!({
            "trayEnabled": true,
            "closeToTray": true,
            "maxConcurrentQueries": 2,
            "exportIncludeDashboardRuns": true,
            "runRetentionCount": 200,
            "runRetentionDays": 30
        })
    );
    // The SMTP port is u16: 65536 is out of range.
    assert!(
        serde_json::from_value::<MonitorEmailSettings>(serde_json::json!({ "port": 65536 }))
            .is_err()
    );
}

#[test]
fn clamp_refresh_sec_enforces_the_minimum() {
    assert_eq!(clamp_refresh_sec(0), 30);
    assert_eq!(clamp_refresh_sec(5), 30);
    assert_eq!(clamp_refresh_sec(29), 30);
    assert_eq!(clamp_refresh_sec(30), 30);
    assert_eq!(clamp_refresh_sec(120), 120);
    assert_eq!(MIN_REFRESH_SEC, 30);
    assert_eq!(REFRESH_WARN_BELOW_SEC, 60);
}

#[test]
fn normalize_refresh_policy_clamps_and_drops_the_seconds_leg() {
    // interval + seconds: clamped to the minimum.
    let clamped = normalize_refresh_policy(RefreshPolicy {
        mode: RefreshMode::Interval,
        refresh_sec: Some(5),
    });
    assert_eq!(clamped.mode, RefreshMode::Interval);
    assert_eq!(clamped.refresh_sec, Some(30));
    // interval + absent seconds: the React `?? MIN_REFRESH_SEC`.
    let defaulted = normalize_refresh_policy(RefreshPolicy {
        mode: RefreshMode::Interval,
        refresh_sec: None,
    });
    assert_eq!(defaulted.refresh_sec, Some(30));
    // A dense interval past the clamp stays itself.
    let kept = normalize_refresh_policy(RefreshPolicy {
        mode: RefreshMode::Interval,
        refresh_sec: Some(120),
    });
    assert_eq!(kept.refresh_sec, Some(120));
    // Non-interval: the seconds leg is DROPPED (React returns `{ mode }`),
    // and the wire proves the key vanishes.
    let dropped = normalize_refresh_policy(RefreshPolicy {
        mode: RefreshMode::Manual,
        refresh_sec: Some(60),
    });
    assert_eq!(dropped.mode, RefreshMode::Manual);
    assert_eq!(dropped.refresh_sec, None);
    assert_eq!(encode(&dropped), serde_json::json!({ "mode": "manual" }));
    let on_open = normalize_refresh_policy(RefreshPolicy {
        mode: RefreshMode::OnOpen,
        refresh_sec: None,
    });
    assert_eq!(on_open.mode, RefreshMode::OnOpen);
    assert_eq!(on_open.refresh_sec, None);
}

#[test]
fn should_warn_refresh_sec_pins_the_threshold() {
    assert!(should_warn_refresh_sec(RefreshPolicy {
        mode: RefreshMode::Interval,
        refresh_sec: Some(30),
    }));
    assert!(should_warn_refresh_sec(RefreshPolicy {
        mode: RefreshMode::Interval,
        refresh_sec: Some(59),
    }));
    assert!(!should_warn_refresh_sec(RefreshPolicy {
        mode: RefreshMode::Interval,
        refresh_sec: Some(60),
    }));
    assert!(!should_warn_refresh_sec(RefreshPolicy {
        mode: RefreshMode::Interval,
        refresh_sec: Some(120),
    }));
    // No seconds leg: nothing to warn about.
    assert!(!should_warn_refresh_sec(RefreshPolicy {
        mode: RefreshMode::Interval,
        refresh_sec: None,
    }));
    // Only interval modes warn.
    assert!(!should_warn_refresh_sec(RefreshPolicy {
        mode: RefreshMode::Manual,
        refresh_sec: Some(30),
    }));
    assert!(!should_warn_refresh_sec(RefreshPolicy {
        mode: RefreshMode::OnOpen,
        refresh_sec: Some(30),
    }));
}

#[test]
fn default_refresh_pins_the_react_constant() {
    assert_eq!(DEFAULT_REFRESH.mode, RefreshMode::Manual);
    assert_eq!(DEFAULT_REFRESH.refresh_sec, None);
    // The exact React literal object: `{"mode": "manual"}` — no
    // refreshSec key.
    assert_eq!(
        encode(&DEFAULT_REFRESH),
        serde_json::json!({ "mode": "manual" })
    );
}

#[test]
fn default_monitor_settings_pins_the_react_constant() {
    let settings = DEFAULT_MONITOR_SETTINGS;
    assert!(settings.tray_enabled);
    assert!(settings.close_to_tray);
    assert_eq!(settings.default_webhook_url, None);
    assert_eq!(settings.email, None);
    assert_eq!(settings.max_concurrent_queries, 2);
    assert!(settings.export_include_dashboard_runs);
    assert_eq!(settings.run_retention_count, 200);
    assert_eq!(settings.run_retention_days, 30);
    // The exact React literal object, key for key: the optional
    // defaultWebhookUrl/email legs are absent, not null.
    assert_eq!(
        encode(&settings),
        serde_json::json!({
            "trayEnabled": true,
            "closeToTray": true,
            "maxConcurrentQueries": 2,
            "exportIncludeDashboardRuns": true,
            "runRetentionCount": 200,
            "runRetentionDays": 30
        })
    );
}
