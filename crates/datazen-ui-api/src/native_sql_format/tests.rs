use super::*;
use serde_json::json;

#[test]
fn native_formatter_settings_and_provider_request_match_the_wire() {
    use NativeSqlFormatLanguage::*;
    assert_eq!(
        NativeSqlFormatLanguage::for_driver("mariadb", Some("mysql")),
        MariaDb
    );
    assert_eq!(
        NativeSqlFormatLanguage::for_driver("cloudberry", Some("postgresql")),
        PostgreSql
    );
    assert_eq!(
        NativeSqlFormatLanguage::for_driver("tsql", None),
        TransactSql
    );
    assert_eq!(NativeSqlFormatLanguage::for_driver("unknown", None), Sql);
    let mut settings = json!({
        "keymapPreset": "dbeaver",
        "sqlFormatOptions": {"indentStyle": "tab", "breakBeforeBooleanOperators": false},
    });
    assert_eq!(shortcut_from_settings(&settings), "Ctrl-Shift-f");
    settings["customKeymap"] = json!({"formatSql": "Mod+Alt+F8"});
    assert_eq!(shortcut_from_settings(&settings), "Mod-Alt-F8");
    let ctx = NativeSqlFormatContext {
        session_generation: 9,
        default_target: NativeQueryDatabase {
            connection_id: "test".into(),
            database: "temporary".into(),
        },
        language: Sqlite,
        options: options_from_settings(&settings).unwrap(),
        shortcut: None,
    };
    assert_eq!(
        serde_json::to_value(ctx.engine_options()).unwrap(),
        json!({
            "language": "sqlite", "keywordCase": "upper", "indentStyle": "standard",
            "tabWidth": 1, "useTabs": true, "logicalOperatorNewline": "after", "linesBetweenQueries": 1,
        })
    );
    settings["sqlFormatOptions"]["linesBetweenQueries"] = json!(-1);
    assert_eq!(
        options_from_settings(&settings)
            .unwrap()
            .lines_between_queries,
        0
    );
    settings["sqlFormatOptions"]["keywordCase"] = json!("invalid");
    assert!(options_from_settings(&settings).is_none());
    assert_eq!(trim_like_react("\u{feff}\u{a0}select\n"), "select");
    assert_eq!(trim_like_react("\u{85}"), "\u{85}");
}
