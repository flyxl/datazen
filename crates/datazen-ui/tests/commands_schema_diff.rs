use datazen_ui::commands::schema_diff::{
    export_plan_sql, RollbackCompletenessVm, SchemaDiffPlanVm, StatementRiskVm,
};
use datazen_ui_api::native_schema_config::Config;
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
    assert!(sql.contains("-- PostgreSQL → MySQL\n\nALTER TABLE users"));
}

#[test]
fn config_json_v2_parses_with_optional_sections_absent() {
    let old = json!({
        "version": 2, "sourceConnectionId": "source", "targetConnectionId": "target",
        "tables": ["public.users"], "allowDestructive": false
    });
    let config = Config::parse(&old.to_string()).unwrap();
    assert_eq!(config.version, 2);
    assert_eq!(config.tables, ["public.users"]);
    assert!(config.target_only_tables.is_empty());
    assert!(config.source_objects.is_empty());
    assert!(config.include_indexes);
    assert!(!config.require_rollback);
    assert!(!config.allow_destructive);
    let current = json!({
        "version": 2, "sourceConnectionId": "source", "targetConnectionId": "target",
        "tables": [], "allowDestructive": true, "includeIndexes": true, "requireRollback": true,
        "sourceObjects": [{ "kind": "view", "schema": "public", "name": "v1" }],
        "targetOnlyTables": ["archive"]
    });
    let config = Config::parse(&current.to_string()).unwrap();
    assert!(config.include_indexes && config.require_rollback && config.allow_destructive);
    assert_eq!(config.target_only_tables, ["archive"]);
    assert_eq!(config.source_objects[0].name, "v1");
    assert_eq!(config.source_objects[0].kind, "view");
    assert_eq!(config.source_objects[0].schema.as_deref(), Some("public"));
    let mut invalid = old.clone();
    invalid["targetOnlyTables"] = serde_json::Value::Null;
    assert!(Config::parse(&invalid.to_string()).is_err());
    invalid = old;
    invalid["unexpected"] = json!(true);
    assert!(Config::parse(&invalid.to_string()).is_err());
}
