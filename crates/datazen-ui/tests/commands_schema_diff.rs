use datazen_ui::commands::schema_diff::{
    dialect_supports_transactional_ddl, export_plan_sql, identity::SchemaDiffObjectKindVm,
    plan_has_destructive, rollback_completeness_counts, RollbackCompletenessVm,
    SchemaDiffConfigJson, SchemaDiffPlanVm, StatementRiskVm,
};
use serde_json::json;

fn statement(
    sql: &str,
    risk: StatementRiskVm,
    requires_tx: bool,
) -> datazen_ui::commands::schema_diff::wire::PlanStatementVm {
    datazen_ui::commands::schema_diff::wire::PlanStatementVm {
        sql: sql.to_owned(),
        risk,
        rollback_sql: None,
        summary: String::new(),
        requires_transaction: Some(requires_tx),
    }
}

/// The React test's `samplePlan`.
fn sample_plan() -> SchemaDiffPlanVm {
    SchemaDiffPlanVm {
        table: "users".to_owned(),
        tables: vec!["users".to_owned()],
        source_dialect: "postgres".to_owned(),
        target_dialect: "mysql".to_owned(),
        same_dialect: false,
        statements: Vec::new(),
        warnings: Vec::new(),
        requirements: Vec::new(),
        rollback_completeness: RollbackCompletenessVm {
            complete: true,
            missing: Vec::new(),
        },
        plan_id: None,
        type_suggestions: None,
    }
}

#[test]
fn destructive_flags_destructive_and_rewrite_only() {
    let mut plan = sample_plan();
    assert!(!plan_has_destructive(&plan));
    plan.statements = vec![statement(
        "CREATE TABLE t()",
        StatementRiskVm::Additive,
        false,
    )];
    assert!(!plan_has_destructive(&plan));
    plan.statements = vec![statement(
        "DROP TABLE t",
        StatementRiskVm::Destructive,
        false,
    )];
    assert!(plan_has_destructive(&plan));
    plan.statements = vec![statement("ALTER TABLE t", StatementRiskVm::Rewrite, false)];
    assert!(plan_has_destructive(&plan));
}

#[test]
fn transactional_ddl_covers_postgres_and_sqlite_only() {
    for dialect in ["postgresql", "postgres", "SQLite", "POSTGRES"] {
        assert!(dialect_supports_transactional_ddl(dialect), "{dialect}");
    }
    for dialect in ["mysql", "mariadb"] {
        assert!(!dialect_supports_transactional_ddl(dialect), "{dialect}");
    }
}

#[test]
fn rollback_counts_derive_complete_and_missing() {
    let mut plan = sample_plan();
    plan.statements = vec![
        statement("A", StatementRiskVm::Additive, false),
        statement("B", StatementRiskVm::Destructive, false),
    ];
    plan.rollback_completeness = RollbackCompletenessVm {
        complete: false,
        missing: vec!["b".to_owned()],
    };
    let counts = rollback_completeness_counts(&plan);
    assert_eq!(counts.complete, 1);
    assert_eq!(counts.missing, 1);
}

#[test]
fn export_plan_sql_renders_header_and_semicolon_statements() {
    let mut plan = sample_plan();
    plan.tables = vec!["users".to_owned(), "orders".to_owned()];
    plan.source_dialect = "PostgreSQL".to_owned();
    plan.target_dialect = "MySQL".to_owned();
    plan.statements = vec![
        statement(
            "ALTER TABLE users ADD COLUMN c int",
            StatementRiskVm::Additive,
            false,
        ),
        statement("DROP INDEX idx", StatementRiskVm::Destructive, false),
    ];
    let sql = export_plan_sql(&plan);
    assert!(sql.contains("-- Schema Diff Deploy plan"));
    assert!(sql.contains("-- tables: users, orders"));
    assert!(sql.contains("-- PostgreSQL → MySQL"));
    assert!(sql.contains("ALTER TABLE users ADD COLUMN c int;"));
    assert!(sql.contains("DROP INDEX idx;"));
    assert!(sql.ends_with(';'));
    // The header's trailing empty string leaves one blank line before the
    // first statement.
    assert!(sql.contains("-- PostgreSQL → MySQL\n\nALTER TABLE users"));
}

#[test]
fn config_json_v2_parses_with_optional_sections_absent() {
    let config: SchemaDiffConfigJson = serde_json::from_value(json!({
        "version": 2,
        "sourceConnectionId": "source",
        "targetConnectionId": "target",
        "tables": ["public.users"],
        "allowDestructive": false
    }))
    .unwrap();
    assert_eq!(config.version, 2);
    assert_eq!(config.tables, vec!["public.users".to_owned()]);
    assert!(config.target_only_tables.is_none());
    assert!(config.source_objects.is_none());
    assert!(config.include_indexes.is_none());
    // The optional sections ride when present.
    let config: SchemaDiffConfigJson = serde_json::from_value(json!({
        "version": 2,
        "sourceConnectionId": "source",
        "targetConnectionId": "target",
        "tables": [],
        "allowDestructive": true,
        "includeIndexes": true,
        "requireRollback": true,
        "sourceObjects": [{ "kind": "view", "schema": "public", "name": "v1" }],
        "targetOnlyTables": ["archive"]
    }))
    .unwrap();
    assert_eq!(config.include_indexes, Some(true));
    assert_eq!(config.require_rollback, Some(true));
    assert_eq!(
        config.target_only_tables.as_deref(),
        Some(["archive".to_owned()].as_slice())
    );
    let objects = config.source_objects.expect("objects");
    assert_eq!(objects[0].name, "v1");
    assert_eq!(objects[0].kind, SchemaDiffObjectKindVm::View);
}
