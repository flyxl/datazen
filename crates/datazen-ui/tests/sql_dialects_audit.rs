//! Dialect profiles, aliases and fold behavior used by the SQL editor.
use datazen_ui::support::sql_dialects::dialect_profile::{
    builtin_dialect_profile, fold_identifier_for_dialect, list_builtin_dialect_profile_ids,
    normalize_declared_profile, resolve_dialect_profile, DeclaredParameterPolicy,
    DeclaredSqlDialectProfile, FoldCase, ProjectionAliasVisibility, QuoteStyle,
};
#[test]
fn the_builtin_keys_are_the_react_table_in_order() {
    assert_eq!(
        list_builtin_dialect_profile_ids(),
        [
            "standard",
            "generic",
            "postgresql",
            "postgres",
            "pg",
            "sqlite",
            "mysql",
            "mariadb",
            "sqlserver",
            "mssql",
            "duckdb",
            "clickhouse",
            "oracle",
        ]
    );
    for key in list_builtin_dialect_profile_ids() {
        assert!(builtin_dialect_profile(key).is_some(), "{key} resolves");
    }
    assert!(
        builtin_dialect_profile("redis").is_none(),
        "redis has no builtin"
    );
}

#[test]
fn the_profile_rows_match_react() {
    let standard = resolve_dialect_profile("standard", None);
    assert_eq!(standard.quote_style, QuoteStyle::Double);
    assert_eq!(standard.fold_case, FoldCase::Lower);
    assert_eq!(
        standard.projection_alias_visibility,
        ProjectionAliasVisibility::SelectOnly
    );
    assert!(standard.parameter_policy.dollar_positional);
    assert!(!standard.parameter_policy.question);
    assert!(!standard.parameter_policy.at_named);

    let sqlite = resolve_dialect_profile("sqlite", None);
    assert!(sqlite.parameter_policy.question);
    assert!(!sqlite.parameter_policy.dollar_positional);

    let mysql = resolve_dialect_profile("mysql", None);
    assert_eq!(mysql.quote_style, QuoteStyle::Backtick);
    assert_eq!(
        mysql.projection_alias_visibility,
        ProjectionAliasVisibility::OrderGroup
    );
    assert!(mysql.parameter_policy.question);

    let sqlserver = resolve_dialect_profile("sqlserver", None);
    assert_eq!(sqlserver.quote_style, QuoteStyle::Bracket);
    assert_eq!(sqlserver.fold_case, FoldCase::Preserve);
    assert_eq!(
        sqlserver.projection_alias_visibility,
        ProjectionAliasVisibility::Broad
    );
    assert!(sqlserver.parameter_policy.at_named);

    let duckdb = resolve_dialect_profile("duckdb", None);
    assert!(duckdb.parameter_policy.question && duckdb.parameter_policy.dollar_positional);

    let clickhouse = resolve_dialect_profile("clickhouse", None);
    assert_eq!(clickhouse.quote_style, QuoteStyle::Backtick);
    assert_eq!(
        clickhouse.projection_alias_visibility,
        ProjectionAliasVisibility::Broad
    );
    assert!(!clickhouse.parameter_policy.question);

    let oracle = resolve_dialect_profile("oracle", None);
    assert_eq!(oracle.fold_case, FoldCase::Upper);
    assert_eq!(
        oracle.projection_alias_visibility,
        ProjectionAliasVisibility::Broad
    );
}

#[test]
fn aliases_trim_case_and_unknown_ids_resolve_like_react() {
    // Family aliases share the family row.
    assert_eq!(
        resolve_dialect_profile("pg", None),
        resolve_dialect_profile("postgresql", None)
    );
    assert_eq!(
        resolve_dialect_profile("mariadb", None),
        resolve_dialect_profile("mysql", None)
    );
    assert_eq!(
        resolve_dialect_profile("mssql", None),
        resolve_dialect_profile("sqlserver", None)
    );
    assert_eq!(
        resolve_dialect_profile("generic", None),
        resolve_dialect_profile("standard", None)
    );
    // Trim + case-insensitive + empty + unknown -> standard.
    assert_eq!(
        resolve_dialect_profile("  PostgreSQL ", None),
        resolve_dialect_profile("postgresql", None)
    );
    assert_eq!(
        resolve_dialect_profile("", None),
        resolve_dialect_profile("standard", None)
    );
    assert_eq!(
        resolve_dialect_profile("   ", None),
        resolve_dialect_profile("standard", None)
    );
    assert_eq!(
        resolve_dialect_profile("redis", None),
        resolve_dialect_profile("standard", None)
    );
}

#[test]
fn a_declared_profile_replaces_the_family_default_wholesale() {
    let declared = DeclaredSqlDialectProfile {
        quote_style: Some(QuoteStyle::Backtick),
        fold_case: Some(FoldCase::Preserve),
        projection_alias_visibility: Some(ProjectionAliasVisibility::Broad),
        parameter_policy: DeclaredParameterPolicy {
            at_named: None, // omitted -> not accepted
            question: None, // omitted -> not accepted
            dollar_positional: Some(false),
            dollar_named: Some(true),
            template: None,
        },
        reserved_keywords: Some(vec!["select".to_owned()]),
    };
    let profile = normalize_declared_profile(&declared);
    assert_eq!(profile.quote_style, QuoteStyle::Backtick);
    assert_eq!(profile.fold_case, FoldCase::Preserve);
    assert_eq!(
        profile.projection_alias_visibility,
        ProjectionAliasVisibility::Broad
    );
    assert!(
        !profile.parameter_policy.at_named,
        "omitted flags default false"
    );
    assert!(
        !profile.parameter_policy.question,
        "omitted flags default false"
    );
    assert!(!profile.parameter_policy.dollar_positional);
    assert!(profile.parameter_policy.dollar_named);
    assert!(!profile.parameter_policy.template);
    assert_eq!(
        profile.reserved_keywords.as_deref(),
        Some(&["select".to_owned()][..])
    );

    // Resolution prefers the declaration over the builtin row (postgres here
    // would fold lower; the declaration preserves).
    let resolved = resolve_dialect_profile("postgresql", Some(&declared));
    assert_eq!(resolved.fold_case, FoldCase::Preserve);
    assert_eq!(resolved.quote_style, QuoteStyle::Backtick);
}

#[test]
fn folding_follows_the_dialect() {
    assert_eq!(
        fold_identifier_for_dialect("Users", "postgresql", None),
        "users"
    );
    assert_eq!(
        fold_identifier_for_dialect("Users", "oracle", None),
        "USERS"
    );
    assert_eq!(
        fold_identifier_for_dialect("Users", "sqlserver", None),
        "Users"
    );
    // A declared override changes the fold.
    let declared = DeclaredSqlDialectProfile {
        fold_case: Some(FoldCase::Upper),
        ..Default::default()
    };
    assert_eq!(
        fold_identifier_for_dialect("Users", "postgresql", Some(&declared)),
        "USERS"
    );
}
