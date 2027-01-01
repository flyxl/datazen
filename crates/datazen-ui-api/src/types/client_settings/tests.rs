use super::*;

fn decode<T: serde::de::DeserializeOwned>(wire: serde_json::Value) -> T {
    serde_json::from_value(wire).unwrap_or_else(|error| panic!("wire decode failed: {error}"))
}

fn encode<T: serde::Serialize>(value: &T) -> serde_json::Value {
    serde_json::to_value(value).unwrap_or_else(|error| panic!("wire encode failed: {error}"))
}

#[test]
fn the_inline_setting_unions_keep_their_literals() {
    let modes = [
        (ThemePreferenceMode::Light, "light"),
        (ThemePreferenceMode::Dark, "dark"),
        (ThemePreferenceMode::System, "system"),
    ];
    for (value, literal) in modes {
        assert_eq!(value.as_str(), literal);
        let parsed: ThemePreferenceMode = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
    let permissions = [
        (SettingsMcpPermissionMode::ReadOnly, "read_only"),
        (SettingsMcpPermissionMode::SafeWrite, "safe_write"),
        (SettingsMcpPermissionMode::HighRiskWrite, "high_risk_write"),
    ];
    assert_eq!(
        SettingsMcpPermissionMode::default(),
        SettingsMcpPermissionMode::SafeWrite
    );
    assert_eq!(
        SettingsMcpPermissionMode::ALL.map(SettingsMcpPermissionMode::as_str),
        ["read_only", "safe_write", "high_risk_write"]
    );
    for (value, literal) in permissions {
        assert_eq!(value.as_str(), literal);
        let parsed: SettingsMcpPermissionMode = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
    let strategies = [
        (
            SettingsSqlExecutionStrategy::CurrentStatement,
            "current_statement",
        ),
        (SettingsSqlExecutionStrategy::EntireScript, "entire_script"),
        (
            SettingsSqlExecutionStrategy::LargestStatement,
            "largest_statement",
        ),
        (SettingsSqlExecutionStrategy::Ask, "ask"),
    ];
    for (value, literal) in strategies {
        assert_eq!(value.as_str(), literal);
        let parsed: SettingsSqlExecutionStrategy = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
    let cases = [
        (SqlKeywordCase::Upper, "upper"),
        (SqlKeywordCase::Lower, "lower"),
        (SqlKeywordCase::Preserve, "preserve"),
    ];
    for (value, literal) in cases {
        assert_eq!(value.as_str(), literal);
        let parsed: SqlKeywordCase = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
    let indents = [
        (SqlIndentStyle::TwoSpaces, "2spaces"),
        (SqlIndentStyle::FourSpaces, "4spaces"),
        (SqlIndentStyle::Tab, "tab"),
    ];
    for (value, literal) in indents {
        assert_eq!(value.as_str(), literal);
        let parsed: SqlIndentStyle = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
    let quotes = [
        (EditorCompletionQuotePolicy::Unquoted, "unquoted"),
        (EditorCompletionQuotePolicy::Always, "always"),
        (EditorCompletionQuotePolicy::Both, "both"),
    ];
    for (value, literal) in quotes {
        assert_eq!(value.as_str(), literal);
        let parsed: EditorCompletionQuotePolicy = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
    let presets = [
        (KeymapPreset::Default, "default"),
        (KeymapPreset::Dbeaver, "dbeaver"),
        (KeymapPreset::Navicat, "navicat"),
    ];
    for (value, literal) in presets {
        assert_eq!(value.as_str(), literal);
        let parsed: KeymapPreset = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
    let orders = [
        (WorkflowStepResultOrder::Asc, "asc"),
        (WorkflowStepResultOrder::Desc, "desc"),
    ];
    for (value, literal) in orders {
        assert_eq!(value.as_str(), literal);
        let parsed: WorkflowStepResultOrder = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
}

#[test]
fn user_preferences_mix_the_two_optionality_families() {
    let preferences = UserPreferences {
        theme: SettingsThemePreference {
            mode: ThemePreferenceMode::System,
            pack_id: None,
        },
        language: "zh-CN".into(),
        editor_font_size: 14,
        editor_font_family: "JetBrains Mono".into(),
        confirm_on_delete: true,
        auto_commit: false,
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
    };
    let wire = encode(&preferences);
    // `packId` and `sqlSyntaxTheme` keep explicit nulls…
    assert_eq!(wire["theme"]["packId"], serde_json::Value::Null);
    assert_eq!(wire["sqlSyntaxTheme"], serde_json::Value::Null);
    // …while every plain `?:` leg stays absent.
    assert!(wire.get("keymapPreset").is_none());
    assert!(wire.get("sqlFormatOptions").is_none());
    let back: UserPreferences = decode(wire);
    assert_eq!(back, preferences);
    // The legacy payload shapes decode too (absent keys → None).
    let legacy: UserPreferences = decode(serde_json::json!({
        "theme": { "mode": "dark", "packId": "nord" },
        "language": "en",
        "editorFontSize": 13,
        "editorFontFamily": "Menlo",
        "confirmOnDelete": false,
        "autoCommit": true,
        "confirmDangerousExecution": false,
        "defaultPageSize": 100,
        "autoChartOnQuery": true,
        "wappSettings": { "notes": { "open": true } },
        "sqlExecutionStrategy": "ask",
        "sqlSnippets": [
            { "id": "s1", "prefix": "sf", "descriptionKey": "snippet.selectFrom", "template": "SELECT * FROM " }
        ],
    }));
    assert_eq!(legacy.theme.pack_id.as_deref(), Some("nord"));
    assert_eq!(
        legacy.sql_execution_strategy,
        Some(SettingsSqlExecutionStrategy::Ask)
    );
    assert_eq!(legacy.sql_snippets.as_ref().map(|s| s.len()), Some(1));
    assert_eq!(legacy.sql_syntax_theme, None);
}

#[test]
fn execution_settings_pin_their_required_wire() {
    let execution = ExecutionSettings {
        limit_select_results: true,
        query_result_limit: 1_000,
        safe_mode: false,
        connection_pool_size: 4,
        mcp_disabled_tools: vec!["shell".into()],
        mcp_permission_mode: SettingsMcpPermissionMode::SafeWrite,
        mcp_allowed_connection_ids: vec!["c1".into()],
        mcp_allowed_databases: Vec::new(),
        mcp_allowed_namespaces: Vec::new(),
        driver_settings: BTreeMap::new(),
        ai_strict_egress: true,
    };
    let wire = encode(&execution);
    assert_eq!(wire["queryResultLimit"], 1_000);
    assert_eq!(wire["mcpPermissionMode"], "safe_write");
    let back: ExecutionSettings = decode(wire);
    assert_eq!(back, execution);
}
