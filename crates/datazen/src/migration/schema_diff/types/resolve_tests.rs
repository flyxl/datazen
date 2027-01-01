use super::{resolve_table_for_dialect, uses_schema_scope};
#[test]
fn mysql_strips_pg_schema_prefix() {
    assert_eq!(
        resolve_table_for_dialect("mysql", "public.sd_cross_pg_mysql_abc"),
        "sd_cross_pg_mysql_abc"
    );
}
#[test]
fn postgres_keeps_schema_qualified_name() {
    assert_eq!(
        resolve_table_for_dialect("postgresql", "public.users"),
        "public.users"
    );
}

#[test]
fn sqlserver_uses_schema_scope_and_keeps_qualified_relation() {
    assert!(uses_schema_scope("sqlserver"));
    assert!(uses_schema_scope("postgres"));
    assert!(!uses_schema_scope("mysql"));
    assert_eq!(
        resolve_table_for_dialect("sqlserver", "sales.orders"),
        "sales.orders"
    );
}
#[test]
fn bare_name_unchanged_for_all_dialects() {
    assert_eq!(resolve_table_for_dialect("mysql", "users"), "users");
    assert_eq!(resolve_table_for_dialect("postgresql", "users"), "users");
}
