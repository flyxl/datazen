use std::collections::BTreeMap;

use super::*;
use crate::ai_store_types::McpServerTransport;
use crate::types::client_settings::{
    EditorCompletionQuotePolicy, SettingsMcpPermissionMode, SettingsThemePreference,
    ThemePreferenceMode,
};
use crate::types::table_settings::{
    DEFAULT_GRID_ALTERNATING_ROWS, DEFAULT_GRID_AUTO_HIDE_SCROLLBAR, DEFAULT_GRID_DENSITY,
    DEFAULT_GRID_ROW_NUMBERS, DEFAULT_ROW_COUNT_ESTIMATE_THRESHOLD, DEFAULT_ROW_COUNT_MODE,
    DEFAULT_TABLE_SORT,
};

fn decode<T: serde::de::DeserializeOwned>(wire: serde_json::Value) -> T {
    serde_json::from_value(wire).unwrap_or_else(|error| panic!("wire decode failed: {error}"))
}

fn encode<T: serde::Serialize>(value: &T) -> serde_json::Value {
    serde_json::to_value(value).unwrap_or_else(|error| panic!("wire encode failed: {error}"))
}

fn minimal_settings() -> AppSettings {
    AppSettings {
        preferences: UserPreferences {
            theme: SettingsThemePreference {
                mode: ThemePreferenceMode::System,
                pack_id: None,
            },
            language: "en".into(),
            editor_font_size: 13,
            editor_font_family: "Menlo".into(),
            confirm_on_delete: true,
            auto_commit: true,
            confirm_dangerous_execution: true,
            default_page_size: 50,
            auto_chart_on_query: false,
            wapp_settings: BTreeMap::new(),
            editor_completion_quote_policy: None,
            editor_completion_include_table_prefix: None,
            enable_fk_prediction: None,
            keymap_preset: None,
            custom_keymap: None,
            sql_execution_strategy: None,
            sql_syntax_theme: None,
            sql_format_options: None,
            sql_snippets: None,
            workflow_step_result_order: None,
        },
        execution: ExecutionSettings {
            limit_select_results: false,
            query_result_limit: 1_000,
            safe_mode: false,
            connection_pool_size: 5,
            mcp_disabled_tools: Vec::new(),
            mcp_permission_mode: SettingsMcpPermissionMode::ReadOnly,
            mcp_allowed_connection_ids: Vec::new(),
            mcp_allowed_databases: Vec::new(),
            mcp_allowed_namespaces: Vec::new(),
            driver_settings: BTreeMap::new(),
            ai_strict_egress: true,
        },
        log_level: LogLevel::Info,
        log_path: "/tmp/datazen.log".into(),
        mcp_server_enabled: false,
        mcp_http_enabled: None,
        mcp_http_port: None,
        context_dir: "/tmp/context".into(),
        favorites_root: None,
        check_for_updates_on_startup: false,
        monitor: MonitorSettings {
            tray_enabled: false,
            close_to_tray: false,
            default_webhook_url: None,
            email: None,
            max_concurrent_queries: 2,
            export_include_dashboard_runs: false,
            run_retention_count: 200,
            run_retention_days: 30,
        },
        mcp_client_servers: None,
        ai_plugin_tool_ids: None,
        ai_workflow_tool_ids: None,
        onboarding: None,
        row_count_mode: DEFAULT_ROW_COUNT_MODE,
        row_count_estimate_threshold: DEFAULT_ROW_COUNT_ESTIMATE_THRESHOLD,
        default_table_sort: DEFAULT_TABLE_SORT,
        grid_density: DEFAULT_GRID_DENSITY,
        grid_alternating_rows: DEFAULT_GRID_ALTERNATING_ROWS,
        grid_row_numbers: DEFAULT_GRID_ROW_NUMBERS,
        grid_auto_hide_scrollbar: DEFAULT_GRID_AUTO_HIDE_SCROLLBAR,
        value_presentation: StoredValuePresentationSettings {
            version: 1,
            renderers: BTreeMap::new(),
            rules: None,
            column_overrides: None,
        },
    }
}

#[test]
fn log_level_keeps_the_react_literals() {
    let table = [
        (LogLevel::Trace, "trace"),
        (LogLevel::Debug, "debug"),
        (LogLevel::Info, "info"),
        (LogLevel::Warn, "warn"),
        (LogLevel::Error, "error"),
    ];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
        let parsed: LogLevel = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
}

#[test]
fn the_two_legs_flatten_onto_one_top_level_blob() {
    let mut settings = minimal_settings();
    settings.preferences.editor_completion_quote_policy = Some(EditorCompletionQuotePolicy::Always);
    settings.mcp_http_port = Some(0);
    settings.mcp_client_servers = Some(vec![McpServerConfig {
        id: "fs".into(),
        name: "Filesystem".into(),
        transport: McpServerTransport::Stdio,
        command: Some("npx".into()),
        args: None,
        env: None,
        enabled: true,
        enabled_for_ai: Some(false),
    }]);
    settings.onboarding = Some(OnboardingState {
        completed: true,
        version: 1,
    });
    let wire = encode(&settings);
    // The legs' fields sit at the TOP level — TS interface extension's
    // flat runtime shape.
    assert_eq!(wire["language"], "en");
    assert_eq!(wire["editorCompletionQuotePolicy"], "always");
    assert_eq!(wire["mcpPermissionMode"], "read_only");
    assert_eq!(wire["queryResultLimit"], 1_000);
    // `sqlSyntaxTheme` is the ONE field both TS interfaces touch — it
    // lives once, in the flattened leg, with the base's null wire.
    assert_eq!(wire["sqlSyntaxTheme"], serde_json::Value::Null);
    // This file's own fields ride alongside.
    assert_eq!(wire["logLevel"], "info");
    assert_eq!(wire["mcpHttpPort"], 0);
    assert_eq!(wire["mcpClientServers"][0]["transport"], "stdio");
    assert_eq!(wire["onboarding"]["version"], 1);
    assert_eq!(wire["rowCountEstimateThreshold"], 200_000);
    // Plain `?:` legs stay absent.
    assert!(wire.get("favoritesRoot").is_none());
    assert!(wire.get("mcpHttpEnabled").is_none());
    let back: AppSettings = decode(wire);
    assert_eq!(back, settings);
}

#[test]
fn the_db17_grid_quartet_and_row_count_trio_pin_their_wire() {
    let settings = minimal_settings();
    let wire = encode(&settings);
    assert_eq!(wire["rowCountMode"], "auto");
    assert_eq!(wire["defaultTableSort"], "primaryKeyAsc");
    assert_eq!(wire["gridDensity"], "standard");
    assert_eq!(wire["gridAlternatingRows"], true);
    assert_eq!(wire["gridRowNumbers"], true);
    assert_eq!(wire["gridAutoHideScrollbar"], false);
    // The onboarding wizard's absence stays absent (`undefined` or
    // `version < 1` → show wizard).
    assert!(wire.get("onboarding").is_none());
}

#[test]
fn a_settings_blob_with_only_required_keys_decodes() {
    // The legs' required fields + this file's required fields; every
    // optional leg reads as its absence.
    let wire = serde_json::json!({
        "theme": { "mode": "light", "packId": null },
        "language": "zh-CN",
        "editorFontSize": 14,
        "editorFontFamily": "JetBrains Mono",
        "confirmOnDelete": false,
        "autoCommit": false,
        "confirmDangerousExecution": false,
        "defaultPageSize": 100,
        "autoChartOnQuery": true,
        "wappSettings": {},
        "sqlSyntaxTheme": "nord",
        "limitSelectResults": true,
        "queryResultLimit": 500,
        "safeMode": true,
        "connectionPoolSize": 8,
        "mcpDisabledTools": [],
        "mcpPermissionMode": "high_risk_write",
        "mcpAllowedConnectionIds": [],
        "mcpAllowedDatabases": [],
        "mcpAllowedNamespaces": [],
        "driverSettings": {},
        "aiStrictEgress": false,
        "logLevel": "warn",
        "logPath": "/var/log/datazen.log",
        "mcpServerEnabled": true,
        "contextDir": "~/Documents/context",
        "checkForUpdatesOnStartup": true,
        "monitor": {
            "trayEnabled": true,
            "closeToTray": true,
            "maxConcurrentQueries": 2,
            "exportIncludeDashboardRuns": true,
            "runRetentionCount": 200,
            "runRetentionDays": 30
        },
        "rowCountMode": "none",
        "rowCountEstimateThreshold": 0,
        "defaultTableSort": "none",
        "gridDensity": "compact",
        "gridAlternatingRows": false,
        "gridRowNumbers": false,
        "gridAutoHideScrollbar": true,
        "valuePresentation": { "version": 1, "renderers": {} }
    });
    let settings: AppSettings = decode(wire);
    assert_eq!(settings.log_level, LogLevel::Warn);
    // `sqlSyntaxTheme` is the one narrowed field — read it off the
    // flattened leg (`?: string` view: Some iff set).
    assert_eq!(
        settings.preferences.sql_syntax_theme.as_deref(),
        Some("nord")
    );
    assert_eq!(settings.row_count_mode, RowCountMode::None);
    assert_eq!(settings.grid_density, GridDensity::Compact);
    assert_eq!(settings.onboarding, None);
    assert_eq!(settings.mcp_http_port, None);
}
