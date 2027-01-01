use super::is_builtin_type;

#[test]
fn recognizes_postgres_geometric_network_text_search_and_reg_types() {
    for ty in [
        "point",
        "polygon",
        "inet",
        "macaddr8",
        "tsvector",
        "tsquery",
        "regclass",
        "regnamespace",
        "pg_lsn",
    ] {
        assert!(is_builtin_type(ty, "postgresql"), "{ty}");
    }
    assert!(!is_builtin_type("geometry", "postgresql"));
}

#[test]
fn recognizes_mysql_spatial_and_json_types_without_pg_crossovers() {
    for ty in [
        "geometry",
        "point",
        "linestring",
        "multipolygon",
        "geometrycollection",
        "json",
        "inet6",
    ] {
        assert!(is_builtin_type(ty, "mysql"), "{ty}");
    }
    assert!(!is_builtin_type("jsonb", "mysql"));
}
