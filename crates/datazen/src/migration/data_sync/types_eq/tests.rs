use super::*;

#[test]
fn mysql_int_aliases_and_display_width() {
    assert!(types_equivalent("mysql", "INT", "INTEGER"));
    assert!(types_equivalent("mysql", "int(11)", "INT"));
    assert!(types_equivalent("mysql", "BIGINT(20)", "bigint"));
    assert!(!types_equivalent("mysql", "INT", "BIGINT"));
    assert!(!types_equivalent("mysql", "INT", "INT UNSIGNED"));
    assert!(!types_equivalent("mysql", "VARCHAR(20)", "TEXT"));
    assert!(!types_equivalent("mysql", "VARCHAR(20)", "VARCHAR(21)"));
    assert!(types_equivalent("mysql", "BOOL", "BOOLEAN"));
    assert!(!types_equivalent("mysql", "TINYINT(1)", "BOOLEAN"));
    assert!(types_equivalent("mysql", "DECIMAL(10,2)", "NUMERIC(10,2)"));
    assert!(!types_equivalent("mysql", "DECIMAL(10,2)", "DECIMAL(10,3)"));
    assert_eq!(canonical_type("mysql", "INT(11) UNSIGNED"), "INT UNSIGNED");
    assert!(types_equivalent(
        "mysql",
        "INT(11) UNSIGNED",
        "INTEGER UNSIGNED"
    ));
}

#[test]
fn postgres_int_and_varchar_aliases() {
    assert!(types_equivalent("postgresql", "int", "INTEGER"));
    assert!(types_equivalent("postgresql", "int4", "integer"));
    assert!(types_equivalent("postgresql", "int8", "BIGINT"));
    assert!(types_equivalent("postgresql", "BOOL", "boolean"));
    assert!(types_equivalent(
        "postgresql",
        "character varying(20)",
        "VARCHAR(20)"
    ));
    assert!(!types_equivalent("postgresql", "VARCHAR(20)", "TEXT"));
    assert!(!types_equivalent("postgresql", "INTEGER", "BIGINT"));
    assert!(types_equivalent(
        "postgresql",
        "timestamptz",
        "TIMESTAMP WITH TIME ZONE"
    ));
    assert!(types_equivalent("postgresql", "float8", "double precision"));
    assert!(types_equivalent("postgresql", "float4", "real"));
    assert!(types_equivalent(
        "postgresql",
        "timestamp without time zone",
        "TIMESTAMP"
    ));
    assert!(types_equivalent("postgresql", "int2", "smallint"));
    assert!(types_equivalent("postgresql", "character(2)", "CHAR(2)"));
}

#[test]
fn delegates_to_driver_normalizer_when_available() {
    assert!(types_equivalent("postgresql", "int4", "integer"));
    assert!(types_equivalent("mysql", "int(11)", "INT"));
}

#[test]
fn empty_and_unknown_family_are_literal() {
    assert!(types_equivalent("sqlite", "TEXT", "text"));
    assert_eq!(canonical_type("mysql", "  "), "");
    assert!(!types_equivalent("", "INT", "INTEGER"));
}
