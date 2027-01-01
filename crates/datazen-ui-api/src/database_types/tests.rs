use serde_json::json;

use super::*;

#[test]
fn connection_mode_as_str_pins_the_react_literals() {
    assert_eq!(ConnectionMode::Server.as_str(), "server");
    assert_eq!(ConnectionMode::File.as_str(), "file");
    assert_eq!(ConnectionMode::Url.as_str(), "url");
}

#[test]
fn normalize_index_field_blanks_non_digits_and_clamps() {
    assert_eq!(normalize_index_database_field("  ", 15), "0");
    assert_eq!(normalize_index_database_field("abc", 15), "0");
    assert_eq!(normalize_index_database_field("1 2", 15), "0");
    assert_eq!(normalize_index_database_field(" 3 ", 15), "3");
    assert_eq!(normalize_index_database_field("99", 15), "15");
    assert_eq!(normalize_index_database_field("0", 15), "0");
    assert_eq!(normalize_index_database_field("7", 3), "3");
    assert_eq!(
        normalize_index_database_field("999999999999999999999", 15),
        "15"
    );
}

fn meta(label: &str, short: &str, bg: &str) -> DatabaseTypeMeta {
    DatabaseTypeMeta {
        label: label.to_owned(),
        short_label: short.to_owned(),
        icon_bg: bg.to_owned(),
        quote_char: "\"".to_owned(),
        ..Default::default()
    }
}

fn registry() -> DatabaseRegistry {
    DatabaseRegistry::new(
        vec![
            (
                "mysql".to_owned(),
                DatabaseTypeMeta {
                    label: "MySQL".to_owned(),
                    short_label: "My".to_owned(),
                    icon_bg: "bg-orange".to_owned(),
                    quote_char: "`".to_owned(),
                    ..Default::default()
                },
            ),
            (
                "sqlserver".to_owned(),
                DatabaseTypeMeta {
                    label: "SQL Server".to_owned(),
                    short_label: "Ms".to_owned(),
                    icon_bg: "bg-red".to_owned(),
                    quote_char: "[".to_owned(),
                    ..Default::default()
                },
            ),
            (
                "sqlite".to_owned(),
                DatabaseTypeMeta {
                    connection_mode: ConnectionMode::File,
                    ..meta("SQLite", "Sq", "bg-blue")
                },
            ),
            (
                "redis".to_owned(),
                DatabaseTypeMeta {
                    connection_mode: ConnectionMode::Server,
                    ..meta("Redis", "Re", "bg-red")
                },
            ),
        ],
        vec![("db.mysql".to_owned(), "https://x/my.svg".to_owned())],
        vec![("mariadb".to_owned(), "mysql".to_owned())],
        vec![(
            "custom".to_owned(),
            Rc::new(|value: &Value| format!("CUSTOM({value})")) as Rc<SqlValueEscaper>,
        )],
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct OptionItem {
    value: String,
    extra: u32,
}

impl PopularityValue for OptionItem {
    fn value(&self) -> &str {
        &self.value
    }
}

#[test]
fn popularity_order_is_pinned() {
    assert_eq!(DB_TYPE_POPULARITY_ORDER.len(), 26);
    assert_eq!(DB_TYPE_POPULARITY_ORDER[0], "mysql");
    assert_eq!(DB_TYPE_POPULARITY_ORDER[1], "postgresql");
    assert_eq!(DB_TYPE_POPULARITY_ORDER[25], "superset");
}

#[test]
fn popularity_sort_ranks_known_then_unknown_alphabetically() {
    let items = vec![
        OptionItem {
            value: "zzz".to_owned(),
            extra: 1,
        },
        OptionItem {
            value: "sqlite".to_owned(),
            extra: 2,
        },
        OptionItem {
            value: "aaa".to_owned(),
            extra: 3,
        },
        OptionItem {
            value: "mysql".to_owned(),
            extra: 4,
        },
    ];
    let sorted = sort_db_types_by_popularity(&items);
    assert_eq!(
        sorted
            .iter()
            .map(|item| item.value.as_str())
            .collect::<Vec<_>>(),
        vec!["mysql", "sqlite", "aaa", "zzz"]
    );
    assert_eq!(items[0].value, "zzz", "the input is not mutated");
}

#[test]
fn escape_ident_uses_the_driver_quote_char_and_doubles_closers() {
    let registry = registry();
    assert_eq!(escape_ident("col", Some("mysql"), &registry), "`col`");
    assert_eq!(escape_ident("a`b", Some("mysql"), &registry), "`a``b`");
    assert_eq!(
        escape_ident("a\"b", Some("postgres"), &registry),
        "\"a\"\"b\""
    );
    assert_eq!(escape_ident("a]b", Some("sqlserver"), &registry), "[a]]b]");
    assert_eq!(escape_ident("col", None, &registry), "\"col\"");
    assert_eq!(escape_ident("col", Some(""), &registry), "\"col\"");
    assert_eq!(escape_ident("col", Some("unknown"), &registry), "\"col\"");
}

#[test]
fn default_escape_sql_value_covers_null_numbers_bools_strings_and_objects() {
    assert_eq!(default_escape_sql_value(&Value::Null), "NULL");
    assert_eq!(default_escape_sql_value(&json!(42)), "42");
    assert_eq!(default_escape_sql_value(&json!(1.5)), "1.5");
    assert_eq!(default_escape_sql_value(&json!(true)), "TRUE");
    assert_eq!(default_escape_sql_value(&json!(false)), "FALSE");
    assert_eq!(default_escape_sql_value(&json!("O'Brien")), "'O''Brien'");
    assert_eq!(default_escape_sql_value(&json!({"a": 1})), "'{\"a\":1}'");
    assert_eq!(default_escape_sql_value(&json!([1, 2])), "'[1,2]'");
}

#[test]
fn get_escape_sql_value_prefers_a_registered_custom_escaper() {
    let registry = registry();
    assert_eq!(
        get_escape_sql_value(Some("custom"), &registry).escape(&json!(1)),
        "CUSTOM(1)"
    );
    assert_eq!(
        get_escape_sql_value(Some("mysql"), &registry).escape(&json!("x")),
        "'x'"
    );
    assert_eq!(
        get_escape_sql_value(None, &registry).escape(&Value::Null),
        "NULL"
    );
    assert_eq!(
        get_escape_sql_value(Some(""), &registry).escape(&json!(true)),
        "TRUE"
    );
}

#[test]
fn labels_and_icons_fall_back_for_unknown_types() {
    let registry = registry();
    assert_eq!(get_db_label("mysql", &registry), "MySQL");
    assert_eq!(get_db_label("ghost", &registry), "ghost");
    assert_eq!(
        get_db_icon("mysql", &registry),
        DbIconInfo {
            label: "My".to_owned(),
            bg: "bg-orange".to_owned()
        }
    );
    assert_eq!(
        get_db_icon("ghost", &registry),
        DbIconInfo {
            label: "DB".to_owned(),
            bg: "bg-gray-500".to_owned()
        }
    );
}

#[test]
fn icon_maps_are_returned_as_copies() {
    let registry = registry();
    let mut icons = get_driver_icon_map(&registry);
    icons.insert("new".to_owned(), "url".to_owned());
    assert_eq!(icons.len(), 2);
    assert_eq!(get_driver_icon_map(&registry).len(), 1);
    let mut parents = get_driver_icon_parents(&registry);
    parents.insert("other".to_owned(), "mysql".to_owned());
    assert_eq!(parents.len(), 2);
    assert_eq!(get_driver_icon_parents(&registry).len(), 1);
}

#[test]
fn index_field_clamps_and_rejects_dirty_input() {
    assert_eq!(normalize_index_database_field_default(""), "0");
    assert_eq!(normalize_index_database_field_default("   "), "0");
    assert_eq!(normalize_index_database_field_default("abc"), "0");
    assert_eq!(normalize_index_database_field_default("-1"), "0");
    assert_eq!(normalize_index_database_field_default(" 3 "), "3");
    assert_eq!(normalize_index_database_field_default("99"), "15");
    assert_eq!(crate::normalize_index_database_field("12", 9), "9");
    assert_eq!(
        crate::normalize_index_database_field("999999999999999999999999", 15),
        "15"
    );
    assert_eq!(crate::normalize_index_database_field("0", 15), "0");
}

#[test]
fn address_formatting_branches_on_mode_and_ssh() {
    let registry = registry();
    let file = ConnectionAddrInput {
        database_type: "sqlite".to_owned(),
        database: Some("/data/app.db".to_owned()),
        ..Default::default()
    };
    assert_eq!(format_connection_addr(&file, &registry), "/data/app.db");
    assert_eq!(
        format_connection_addr(
            &ConnectionAddrInput {
                database: None,
                ..file
            },
            &registry
        ),
        "SQLite"
    );

    let host = ConnectionAddrInput {
        database_type: "mysql".to_owned(),
        host: Some("db.local".to_owned()),
        database: Some("app".to_owned()),
        ..Default::default()
    };
    assert_eq!(format_connection_addr(&host, &registry), "db.local : app");
    assert_eq!(
        format_connection_addr(
            &ConnectionAddrInput {
                host: None,
                ..host.clone()
            },
            &registry
        ),
        " : app"
    );
    let ssh = ConnectionAddrInput {
        ssh_tunnel: Some(SshTunnelAddr {
            enabled: true,
            host: "bastion".to_owned(),
        }),
        ..host
    };
    assert_eq!(
        format_connection_addr(&ssh, &registry),
        "bastion → db.local : app"
    );
    let disabled = ConnectionAddrInput {
        ssh_tunnel: Some(SshTunnelAddr {
            enabled: false,
            host: "bastion".to_owned(),
        }),
        ..ssh.clone()
    };
    assert_eq!(
        format_connection_addr(&disabled, &registry),
        "db.local : app"
    );
}

#[test]
fn register_metas_merges_with_overwrite_semantics() {
    let mut registry = registry();
    assert_eq!(registry.len(), 4);
    registry.register_metas(vec![
        ("mysql".to_owned(), meta("MariaDB", "Ma", "bg-pink")),
        ("new".to_owned(), meta("New", "Ne", "bg-green")),
    ]);
    assert_eq!(registry.len(), 5);
    assert_eq!(get_db_label("mysql", &registry), "MariaDB");
    assert_eq!(get_db_icon("new", &registry).label, "Ne");
    assert_eq!(
        escape_ident("x", Some("mysql"), &registry),
        "\"x\"",
        "the replacement meta is used"
    );
    assert_eq!(
        get_driver_icon_map(&registry).len(),
        1,
        "icons are unaffected"
    );
}

#[test]
fn crate_root_surface_is_reexported() {
    let _ = crate::sort_db_types_by_popularity::<String>(&[]);
    let _ = crate::escape_ident;
    let _ = crate::default_escape_sql_value;
    let _ = crate::get_escape_sql_value;
    let _ = crate::get_db_label;
    let _ = crate::get_db_icon;
    let _ = crate::get_driver_icon_map;
    let _ = crate::get_driver_icon_parents;
    let _ = crate::normalize_index_database_field;
    let _ = crate::normalize_index_database_field_default;
    let _ = crate::format_connection_addr;
    let _ = crate::DB_TYPE_POPULARITY_ORDER;
    assert_eq!(crate::DEFAULT_MAX_DATABASE_INDEX, 15);
    let _: Option<crate::DatabaseRegistry> = None;
    let _: Option<crate::DatabaseTypeMeta> = None;
    let _: Option<crate::DbIconInfo> = None;
    let _: Option<crate::EscapeSqlValue> = None;
    let _: Option<crate::ConnectionAddrInput> = None;
    let _: Option<crate::SshTunnelAddr> = None;
}
