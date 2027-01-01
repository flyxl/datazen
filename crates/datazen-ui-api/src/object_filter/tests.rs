#[test]
fn tree_wildcards_cover_each_line_without_changing_single_line_rules() {
    use super::{NameWildcard, ObjectFilterPrefs};
    let filter = ObjectFilterPrefs {
        table_name_include: Some(" 客户*Report ".into()),
        table_name_exclude: Some("客户*old*".into()),
        ..Default::default()
    };
    for br in ["\n", "\r", "\u{2028}", "\u{2029}"] {
        let name = format!("客户{br}REPORT");
        assert!(NameWildcard::WholeName.accepts(&name, &filter));
        assert!(!NameWildcard::SingleLine.accepts(&name, &filter));
        assert!(!NameWildcard::WholeName.accepts(&format!("客户{br}old.Report"), &filter));
    }
    assert!(NameWildcard::WholeName.matches("发票.a[1]", "*.a[1]"));
    assert!(!NameWildcard::WholeName.matches("发票Xa1", "*.a[1]"));
}

use serde_json::json;

use super::*;

fn conn_with_options(options: Option<Value>) -> ConnectionConfig {
    ConnectionConfig {
        id: "c1".to_owned(),
        name: "Local".to_owned(),
        database_type: "postgres".to_owned(),
        host: None,
        port: None,
        database: None,
        schema: None,
        username: None,
        password: None,
        ssl_mode: crate::SslMode::Disable,
        connection_timeout: None,
        max_pool_size: None,
        ssh_tunnel: None,
        tunnel_kind: None,
        tunnel_id: None,
        http_proxy_tunnel: None,
        websocket_tunnel: None,
        color_tag: None,
        group: None,
        last_connected_at: None,
        server_version: None,
        options: options.and_then(|value| value.as_object().cloned()),
        read_only: None,
        pinned: None,
    }
}

fn table(name: &str, schema: Option<&str>, table_type: TableType) -> TableInfo {
    TableInfo {
        name: name.to_owned(),
        schema: schema.map(str::to_owned),
        table_type,
        row_count: None,
    }
}

#[test]
fn prefs_read_only_the_expected_field_shapes() {
    let conn = conn_with_options(Some(json!({"objectFilter": {
        "hideSystemSchemas": true,
        "tableNameInclude": "user*",
        "tableNameExclude": 42
    }})));
    assert_eq!(
        get_object_filter(&conn),
        ObjectFilterPrefs {
            hide_system_schemas: Some(true),
            table_name_include: Some("user*".to_owned()),
            table_name_exclude: None,
        }
    );

    let conn = conn_with_options(Some(json!({"objectFilter": []})));
    assert_eq!(get_object_filter(&conn), ObjectFilterPrefs::default());
    let conn = conn_with_options(Some(json!({"objectFilter": "nope"})));
    assert_eq!(get_object_filter(&conn), ObjectFilterPrefs::default());
}

#[test]
fn system_names_are_recognized() {
    for name in [
        "information_schema",
        "PG_CATALOG",
        "pg_toast",
        "pg_extra",
        "sys",
    ] {
        assert!(is_system_schema_name(name), "{name}");
    }
    assert!(!is_system_schema_name("public"));
    for name in ["Postgres", "template1", "MYSQL"] {
        assert!(is_system_database_name(name), "{name}");
    }
    assert!(!is_system_database_name("app"));
}

#[test]
fn glob_and_substring_patterns() {
    assert!(match_name_pattern("anything", ""));
    assert!(match_name_pattern("anything", "   "));
    assert!(match_name_pattern("Users", "user"));
    assert!(match_name_pattern("users_table", "users*"));
    assert!(match_name_pattern("users", "*ers"));
    assert!(match_name_pattern("users", "u*s"));
    assert!(!match_name_pattern("users", "u*r"));
    assert!(match_name_pattern("a.b", "a.b"));
    assert!(!match_name_pattern("axb", "a.b"), "only * is a wildcard");
    assert!(match_name_pattern("abc", "***"));
}

#[test]
fn wildcard_can_consume_a_leading_literal_asterisk_in_the_name() {
    assert!(match_name_pattern("*Users", "*"));
    assert!(match_name_pattern("*Users", "*users"));
    assert!(match_name_pattern("users_*2026", "users_*"));
    assert!(!match_name_pattern("*Users", "users*"));
}

#[test]
fn anchored_wildcard_keeps_react_regex_metacharacters_literal() {
    let pattern = r"  APP.*[?]+\^{}$()|  ";
    assert!(match_name_pattern(r"app.data[?]+\^{}$()|", pattern));
    assert!(!match_name_pattern(r"appXdata[?]+\^{}$()|", pattern));
    assert!(!match_name_pattern(r"prefix-app.data[?]+\^{}$()|", pattern));
    assert!(!match_name_pattern(r"app.data[?]+\^{}$()|suffix", pattern));
}

#[test]
fn wildcard_does_not_consume_ecmascript_line_terminators() {
    for line_break in ['\n', '\r', '\u{2028}', '\u{2029}'] {
        let name = format!("app{line_break}users");
        assert!(!match_name_pattern(&name, "app*users"));
        assert!(!match_name_pattern(&name, "*"));
        assert!(match_name_pattern(&name, &format!("app*{line_break}users")));
        assert!(
            match_name_pattern(&name, &format!("p{line_break}u")),
            "substring stays literal"
        );
    }
    assert!(
        match_name_pattern("app\tusers", "app*users"),
        "tab is not a line terminator"
    );
}

#[test]
fn include_then_exclude_decide_table_matching() {
    let filter = ObjectFilterPrefs {
        table_name_include: Some("user*".to_owned()),
        table_name_exclude: Some("*archive*".to_owned()),
        ..Default::default()
    };
    assert!(matches_table_name_filter("users", &filter));
    assert!(!matches_table_name_filter("orders", &filter));
    assert!(!matches_table_name_filter("users_archive", &filter));
    let empty = ObjectFilterPrefs::default();
    assert!(matches_table_name_filter("orders", &empty));
}

#[test]
fn schema_database_and_table_visibility_follow_hide_flag() {
    let hidden = ObjectFilterPrefs {
        hide_system_schemas: Some(true),
        ..Default::default()
    };
    assert!(!should_show_schema("pg_catalog", &hidden));
    assert!(!should_show_database("postgres", &hidden));
    assert!(should_show_schema("public", &hidden));
    assert!(should_show_database("app", &hidden));
    let shown = ObjectFilterPrefs::default();
    assert!(should_show_schema("pg_catalog", &shown));
}

#[test]
fn table_items_filter_on_type_schema_and_name() {
    let items = vec![
        table("users", Some("public"), TableType::Table),
        table("pg_stat", Some("pg_catalog"), TableType::Table),
        table("internal", None, TableType::SystemTable),
        table("orders", Some("public"), TableType::View),
    ];
    let filter = ObjectFilterPrefs {
        hide_system_schemas: Some(true),
        table_name_exclude: Some("orders".to_owned()),
        ..Default::default()
    };
    let kept = filter_table_items(&items, &filter);
    assert_eq!(
        kept.iter()
            .map(|item| item.name.as_str())
            .collect::<Vec<_>>(),
        vec!["users"]
    );
}

#[test]
fn writing_prefs_preserves_other_options_and_drops_absent_fields() {
    let conn = conn_with_options(Some(json!({"other": 1})));
    let filter = ObjectFilterPrefs {
        hide_system_schemas: Some(false),
        ..Default::default()
    };
    let updated = with_object_filter_options(&conn, &filter);
    let options = updated.options.expect("options");
    assert_eq!(options.get("other"), Some(&json!(1)));
    assert_eq!(
        options.get("objectFilter"),
        Some(&json!({"hideSystemSchemas": false}))
    );
    assert_eq!(
        conn.options.as_ref().and_then(|o| o.get("objectFilter")),
        None
    );
}

#[test]
fn crate_root_surface_is_reexported() {
    let _ = crate::get_object_filter;
    let _ = crate::is_system_schema_name;
    let _ = crate::is_system_database_name;
    let _ = crate::match_name_pattern;
    let _ = crate::matches_table_name_filter;
    let _ = crate::should_show_schema;
    let _ = crate::should_show_database;
    let _ = crate::filter_table_items;
    let _ = crate::with_object_filter_options;
    let _: Option<crate::ObjectFilterPrefs> = None;
}
