use super::*;
use super::super::types::StatementRisk;
use datazen_driver_api::{
    MigrationCapabilities, MigrationOperation as DriverOperation, MigrationRenderer, MigrationRisk,
    MigrationStatement,
};

struct TestRenderer;
impl MigrationRenderer for TestRenderer {
    fn render(&self, operation: &DriverOperation) -> Result<MigrationStatement, String> {
        match operation {
            DriverOperation::CreateView { view } => Ok(MigrationStatement {
                sql: format!("CREATE VIEW {} AS {}", view.name, view.definition),
                risk: MigrationRisk::Additive,
                rollback_sql: Some(format!("DROP VIEW {}", view.name)),
                summary: format!("CREATE VIEW {}", view.name),
            }),
            DriverOperation::ReplaceView { current, desired } => Ok(MigrationStatement {
                sql: format!("REPLACE VIEW {} AS {}", desired.name, desired.definition),
                risk: MigrationRisk::Rewrite,
                rollback_sql: Some(format!(
                    "REPLACE VIEW {} AS {}",
                    current.name, current.definition
                )),
                summary: format!("REPLACE VIEW {}", desired.name),
            }),
            DriverOperation::DropView { view } => Ok(MigrationStatement {
                sql: format!("DROP VIEW {}", view.name),
                risk: MigrationRisk::Destructive,
                rollback_sql: Some(format!("CREATE VIEW {} AS {}", view.name, view.definition)),
                summary: format!("DROP VIEW {}", view.name),
            }),
            DriverOperation::CreateRoutine { routine } => Ok(MigrationStatement {
                sql: routine.definition.clone(),
                risk: MigrationRisk::Additive,
                rollback_sql: Some(format!("DROP {} {}", routine.kind.as_str(), routine.name)),
                summary: format!("CREATE {} {}", routine.kind.as_str(), routine.name),
            }),
            DriverOperation::ReplaceRoutine { desired, current } => Ok(MigrationStatement {
                sql: desired.definition.clone(),
                risk: MigrationRisk::Rewrite,
                rollback_sql: Some(current.definition.clone()),
                summary: format!("REPLACE {} {}", desired.kind.as_str(), desired.name),
            }),
            DriverOperation::DropRoutine { routine } => Ok(MigrationStatement {
                sql: format!("DROP {} {}", routine.kind.as_str(), routine.name),
                risk: MigrationRisk::Destructive,
                rollback_sql: Some(routine.definition.clone()),
                summary: format!("DROP {} {}", routine.kind.as_str(), routine.name),
            }),
            DriverOperation::CreateTrigger { trigger } => Ok(MigrationStatement {
                sql: trigger.definition.clone(),
                risk: MigrationRisk::Additive,
                rollback_sql: Some(format!("DROP TRIGGER {}", trigger.name)),
                summary: format!("CREATE TRIGGER {}", trigger.name),
            }),
            DriverOperation::ReplaceTrigger { desired, current } => Ok(MigrationStatement {
                sql: desired.definition.clone(),
                risk: MigrationRisk::Rewrite,
                rollback_sql: Some(current.definition.clone()),
                summary: format!("REPLACE TRIGGER {}", desired.name),
            }),
            DriverOperation::DropTrigger { trigger } => Ok(MigrationStatement {
                sql: format!("DROP TRIGGER {}", trigger.name),
                risk: MigrationRisk::Destructive,
                rollback_sql: Some(trigger.definition.clone()),
                summary: format!("DROP TRIGGER {}", trigger.name),
            }),
            DriverOperation::CreateSequence { sequence } => Ok(MigrationStatement {
                sql: sequence.definition.clone(),
                risk: MigrationRisk::Additive,
                rollback_sql: Some(format!(
                    "DROP SEQUENCE {}.{}",
                    sequence.schema.as_deref().unwrap_or_default(),
                    sequence.name
                )),
                summary: format!("CREATE SEQUENCE {}", sequence.name),
            }),
            DriverOperation::ReplaceSequence { current, desired } => Ok(MigrationStatement {
                sql: desired.definition.clone(),
                risk: MigrationRisk::Destructive,
                rollback_sql: Some(current.definition.clone()),
                summary: format!("REPLACE SEQUENCE {}", desired.name),
            }),
            DriverOperation::DropSequence { sequence } => Ok(MigrationStatement {
                sql: format!(
                    "DROP SEQUENCE {}.{}",
                    sequence.schema.as_deref().unwrap_or_default(),
                    sequence.name
                ),
                risk: MigrationRisk::Destructive,
                rollback_sql: Some(sequence.definition.clone()),
                summary: format!("DROP SEQUENCE {}", sequence.name),
            }),
            DriverOperation::CreateType { type_definition } => Ok(MigrationStatement {
                sql: type_definition.definition.clone(),
                risk: MigrationRisk::Additive,
                rollback_sql: Some(format!("DROP TYPE {}", type_definition.name)),
                summary: format!("CREATE TYPE {}", type_definition.name),
            }),
            DriverOperation::ReplaceType { current, desired } => Ok(MigrationStatement {
                sql: desired.definition.clone(),
                risk: MigrationRisk::Destructive,
                rollback_sql: Some(current.definition.clone()),
                summary: format!("REPLACE TYPE {}", desired.name),
            }),
            DriverOperation::DropType { type_definition } => Ok(MigrationStatement {
                sql: format!("DROP TYPE {}", type_definition.name),
                risk: MigrationRisk::Destructive,
                rollback_sql: Some(type_definition.definition.clone()),
                summary: format!("DROP TYPE {}", type_definition.name),
            }),
            _ => Err("unexpected operation".into()),
        }
    }
}

struct TestCapabilities {
    replace: bool,
}
impl MigrationCapabilities for TestCapabilities {
    fn supports(&self, operation: &DriverOperation) -> bool {
        !matches!(operation, DriverOperation::ReplaceView { .. }) || self.replace
    }
}

fn plan(
    source: &[SchemaObjectSnapshot],
    target: &[SchemaObjectSnapshot],
    allow: bool,
) -> SchemaDiffPlan {
    build_view_migration_plan_with_components(
        source,
        target,
        "postgresql",
        "postgresql",
        allow,
        &TestRenderer,
        &TestCapabilities { replace: true },
    )
}

#[test]
fn creates_missing_view_and_returns_rollback() {
    let result = plan(
        &[SchemaObjectSnapshot::view(
            Some("public"),
            "active_users",
            "SELECT id FROM users",
        )],
        &[],
        false,
    );
    assert!(result.requirements.is_empty());
    assert_eq!(result.statements.len(), 1);
    assert_eq!(result.statements[0].risk, StatementRisk::Additive);
    assert!(result.statements[0].rollback_sql.is_some());
    assert_eq!(result.tables, vec!["public.active_users"]);
}

#[test]
fn replaces_changed_view_and_drops_extra_only_with_destructive_approval() {
    let source = [SchemaObjectSnapshot::view(
        None,
        "active_users",
        "SELECT id, email FROM users",
    )];
    let target = [
        SchemaObjectSnapshot::view(None, "active_users", "SELECT id FROM users"),
        SchemaObjectSnapshot::view(None, "legacy_users", "SELECT id FROM legacy_users"),
    ];
    let safe = plan(&source, &target, false);
    assert_eq!(safe.statements.len(), 1);
    assert!(safe.statements[0].sql.contains("REPLACE VIEW active_users"));
    assert!(safe
        .warnings
        .iter()
        .any(|warning| warning.contains("view:legacy_users")));

    let approved = plan(&source, &target, true);
    assert_eq!(approved.statements.len(), 2);
    assert!(approved
        .statements
        .iter()
        .any(|statement| statement.risk == StatementRisk::Destructive));
    assert!(approved.rollback_completeness.complete);
}

#[test]
fn rejects_cross_dialect_and_unsupported_replacement_before_rendering() {
    let source = [SchemaObjectSnapshot::view(None, "v", "SELECT 1")];
    let cross = build_view_migration_plan_with_components(
        &source,
        &[],
        "postgresql",
        "mysql",
        false,
        &TestRenderer,
        &TestCapabilities { replace: true },
    );
    assert!(cross.statements.is_empty());
    assert!(cross.requirements.iter().any(|requirement| matches!(
        requirement,
        PlanRequirement::Unsupported { reason, .. }
            if reason.contains("matching source and target dialects")
    )));

    let unsupported = build_view_migration_plan_with_components(
        &source,
        &[SchemaObjectSnapshot::view(None, "v", "SELECT 2")],
        "postgresql",
        "postgresql",
        false,
        &TestRenderer,
        &TestCapabilities { replace: false },
    );
    assert!(unsupported.statements.is_empty());
    assert!(unsupported.requirements.iter().any(|requirement| matches!(
        requirement,
        PlanRequirement::Unsupported { operation, .. } if operation == "view:v"
    )));
}

#[test]
fn rejects_invalid_and_duplicate_metadata() {
    let invalid = plan(
        &[SchemaObjectSnapshot::view(
            None,
            "v",
            "SELECT 1; DROP TABLE users",
        )],
        &[],
        false,
    );
    assert!(invalid.statements.is_empty());
    assert!(!invalid.requirements.is_empty());

    let duplicate = plan(
        &[
            SchemaObjectSnapshot::view(Some("public"), "v", "SELECT 1"),
            SchemaObjectSnapshot::view(Some("public"), "v", "SELECT 2"),
        ],
        &[],
        false,
    );
    assert!(duplicate.requirements.iter().any(|requirement| matches!(
        requirement,
        PlanRequirement::Unsupported { reason, .. }
            if reason.contains("duplicate view identities")
    )));
}

fn routine(kind: ObjectKind, name: &str, definition: &str) -> SchemaObjectSnapshot {
    SchemaObjectSnapshot::routine(kind, Some("public"), name, Some("integer"), definition)
}

fn sequence(name: &str, increment: i64) -> SchemaObjectSnapshot {
    SchemaObjectSnapshot::sequence(
        Some("public"),
        name,
        &format!(
            "CREATE SEQUENCE \"public\".\"{name}\" AS bigint INCREMENT BY {increment} MINVALUE 1 MAXVALUE 9223372036854775807 START WITH 1 CACHE 1 NO CYCLE;"
        ),
    )
}

#[test]
fn routine_trigger_plan_creates_replaces_and_drops_with_destructive_gate() {
    let source = [
        routine(
            ObjectKind::Function,
            "calculate_total",
            "CREATE FUNCTION calculate_total(integer) RETURNS integer AS $$ SELECT 1 $$",
        ),
        SchemaObjectSnapshot::trigger(
            Some("public"),
            "audit_insert",
            Some("public"),
            "orders",
            "CREATE TRIGGER audit_insert AFTER INSERT ON orders EXECUTE FUNCTION audit()",
        ),
    ];
    let target = [
        routine(
            ObjectKind::Function,
            "calculate_total",
            "CREATE FUNCTION calculate_total(integer) RETURNS integer AS $$ SELECT 2 $$",
        ),
        SchemaObjectSnapshot::trigger(
            Some("public"),
            "old_trigger",
            Some("public"),
            "orders",
            "CREATE TRIGGER old_trigger AFTER INSERT ON orders EXECUTE FUNCTION audit()",
        ),
    ];
    let safe = build_routine_trigger_migration_plan_with_components(
        &source,
        &target,
        "postgresql",
        "postgresql",
        false,
        &TestRenderer,
        &TestCapabilities { replace: true },
    );
    assert_eq!(safe.statements.len(), 2);
    assert!(safe.statements[0].summary.contains("REPLACE function"));
    assert!(safe
        .statements
        .iter()
        .any(|statement| statement.summary.contains("CREATE TRIGGER audit_insert")));
    assert!(safe
        .warnings
        .iter()
        .any(|warning| warning.contains("old_trigger")));

    let approved = build_routine_trigger_migration_plan_with_components(
        &source,
        &target,
        "postgresql",
        "postgresql",
        true,
        &TestRenderer,
        &TestCapabilities { replace: true },
    );
    assert_eq!(approved.statements.len(), 3);
    assert!(approved
        .statements
        .iter()
        .any(|statement| statement.risk == StatementRisk::Destructive));
}

#[test]
fn routine_trigger_plan_fails_closed_for_cross_dialect_sqlite_and_bad_ddl() {
    let source = [routine(
        ObjectKind::Function,
        "calculate_total",
        "CREATE FUNCTION calculate_total(integer) RETURNS integer AS $$ SELECT 1 $$",
    )];
    let cross = build_routine_trigger_migration_plan_with_components(
        &source,
        &[],
        "postgresql",
        "mysql",
        false,
        &TestRenderer,
        &TestCapabilities { replace: true },
    );
    assert!(cross.statements.is_empty());
    assert!(cross.requirements.iter().any(|requirement| matches!(
        requirement,
        PlanRequirement::Unsupported { reason, .. }
            if reason.contains("matching source and target dialects")
    )));

    let bad = [routine(ObjectKind::Function, "calculate_total", "SELECT 1")];
    let plan = build_routine_trigger_migration_plan_with_components(
        &bad,
        &[],
        "postgresql",
        "postgresql",
        false,
        &TestRenderer,
        &TestCapabilities { replace: true },
    );
    assert!(plan.statements.is_empty());
    assert!(!plan.requirements.is_empty());

    let sqlite = build_routine_trigger_migration_plan(&source, &[], "sqlite", "sqlite", false);
    assert!(sqlite.statements.is_empty());
    assert!(!sqlite.requirements.is_empty());
}

#[test]
fn test_tester_overloaded_routine_definition_must_match_requested_signature() {
    // A catalog lookup for lookup(integer) must not accept DDL for the
    // different lookup(text) overload. Otherwise a reviewed replacement
    // could deploy the wrong definition while retaining the requested
    // overload identity for later destructive operations.
    let source = [SchemaObjectSnapshot::routine(
        ObjectKind::Function,
        Some("public"),
        "lookup",
        Some("integer"),
        "CREATE FUNCTION lookup(text) RETURNS integer AS $$ SELECT 1 $$",
    )];
    let plan = build_routine_trigger_migration_plan_with_components(
        &source,
        &[],
        "postgresql",
        "postgresql",
        false,
        &TestRenderer,
        &TestCapabilities { replace: true },
    );
    assert!(plan.statements.is_empty());
    assert!(plan.requirements.iter().any(|requirement| matches!(
        requirement,
        PlanRequirement::Unsupported { reason, .. }
            if reason.contains("signature")
    )));
}

#[test]
fn sequence_plan_creates_replaces_and_requires_destructive_drop_approval() {
    let source = [sequence("orders_id_seq", 10)];
    let target = [sequence("orders_id_seq", 1), sequence("legacy_seq", 1)];
    let safe = build_sequence_migration_plan_with_components(
        &source,
        &target,
        "postgresql",
        "postgresql",
        false,
        &TestRenderer,
        &TestCapabilities { replace: true },
    );
    assert_eq!(safe.statements.len(), 1);
    assert_eq!(safe.statements[0].risk, StatementRisk::Destructive);
    assert!(safe
        .warnings
        .iter()
        .any(|warning| warning.contains("legacy_seq")));

    let approved = build_sequence_migration_plan_with_components(
        &source,
        &target,
        "postgresql",
        "postgresql",
        true,
        &TestRenderer,
        &TestCapabilities { replace: true },
    );
    assert_eq!(approved.statements.len(), 2);
    assert!(approved
        .statements
        .iter()
        .any(|statement| statement.summary.contains("DROP SEQUENCE legacy_seq")));
}

#[test]
fn sequence_plan_fails_closed_for_cross_dialect_bad_ddl_and_identity_mismatch() {
    let valid = sequence("orders_id_seq", 1);
    let cross = build_sequence_migration_plan_with_components(
        &[valid.clone()],
        &[],
        "postgresql",
        "mysql",
        false,
        &TestRenderer,
        &TestCapabilities { replace: true },
    );
    assert!(cross.statements.is_empty());
    assert!(cross.requirements.iter().any(|requirement| matches!(
        requirement,
        PlanRequirement::Unsupported { reason, .. }
            if reason.contains("matching source and target dialects")
    )));

    let mismatch = SchemaObjectSnapshot::sequence(
        Some("public"),
        "orders_id_seq",
        "CREATE SEQUENCE \"public\".\"other_seq\" AS bigint INCREMENT BY 1 MINVALUE 1 MAXVALUE 9223372036854775807 START WITH 1 CACHE 1 NO CYCLE;",
    );
    let bad = build_sequence_migration_plan_with_components(
        &[mismatch],
        &[],
        "postgresql",
        "postgresql",
        false,
        &TestRenderer,
        &TestCapabilities { replace: true },
    );
    assert!(bad.statements.is_empty());
    assert!(bad.requirements.iter().any(|requirement| matches!(
        requirement,
        PlanRequirement::Unsupported { reason, .. }
            if reason.contains("identity")
    )));

    let unqualified = SchemaObjectSnapshot::sequence(
        None,
        "orders_id_seq",
        "CREATE SEQUENCE \"orders_id_seq\" AS bigint INCREMENT BY 1 MINVALUE 1 MAXVALUE 9223372036854775807 START WITH 1 CACHE 1 NO CYCLE;",
    );
    let missing_schema = build_sequence_migration_plan_with_components(
        &[unqualified],
        &[],
        "postgresql",
        "postgresql",
        false,
        &TestRenderer,
        &TestCapabilities { replace: true },
    );
    assert!(missing_schema.statements.is_empty());
    assert!(missing_schema
        .requirements
        .iter()
        .any(|requirement| matches!(
            requirement,
            PlanRequirement::Unsupported { reason, .. }
                if reason.contains("schema-qualified")
        )));
}

#[test]
fn sequence_plan_fails_closed_for_mysql_sqlite_and_unregistered_drivers() {
    let source = [sequence("orders_id_seq", 1)];
    for dialect in ["mysql", "sqlite"] {
        let plan = build_sequence_migration_plan(&source, &[], dialect, dialect, false);
        assert!(
            plan.statements.is_empty(),
            "{dialect} must reject sequences"
        );
        assert!(
            !plan.requirements.is_empty(),
            "{dialect} must explain rejection"
        );
    }
    let unsupported = build_sequence_migration_plan(&source, &[], "redis", "redis", false);
    assert!(unsupported.statements.is_empty());
    assert!(!unsupported.requirements.is_empty());
}

#[test]
fn type_plan_creates_replaces_and_requires_destructive_drop_approval() {
    let source = [SchemaObjectSnapshot::type_definition(
        Some("public"),
        "mood",
        "CREATE TYPE public.mood AS ENUM ('sad', 'happy')",
    )];
    let target = [
        SchemaObjectSnapshot::type_definition(
            Some("public"),
            "mood",
            "CREATE TYPE public.mood AS ENUM ('sad')",
        ),
        SchemaObjectSnapshot::type_definition(
            Some("public"),
            "legacy_mood",
            "CREATE TYPE public.legacy_mood AS ENUM ('legacy')",
        ),
    ];
    let safe = build_type_migration_plan_with_components(
        &source,
        &target,
        "postgresql",
        "postgresql",
        false,
        &TestRenderer,
        &TestCapabilities { replace: true },
    );
    assert_eq!(safe.statements.len(), 1);
    assert_eq!(safe.statements[0].risk, StatementRisk::Destructive);
    assert!(safe
        .warnings
        .iter()
        .any(|warning| warning.contains("legacy_mood")));

    let approved = build_type_migration_plan_with_components(
        &source,
        &target,
        "postgresql",
        "postgresql",
        true,
        &TestRenderer,
        &TestCapabilities { replace: true },
    );
    assert_eq!(approved.statements.len(), 2);
    assert!(approved
        .statements
        .iter()
        .any(|statement| statement.summary.contains("DROP TYPE legacy_mood")));
}

#[test]
fn type_plan_fails_closed_for_cross_dialect_and_unsafe_ddl() {
    let source = [SchemaObjectSnapshot::type_definition(
        Some("public"),
        "mood",
        "CREATE TYPE public.mood AS ENUM ('happy')",
    )];
    let cross = build_type_migration_plan_with_components(
        &source,
        &[],
        "postgresql",
        "sqlserver",
        false,
        &TestRenderer,
        &TestCapabilities { replace: true },
    );
    assert!(cross.statements.is_empty());
    assert!(cross.requirements.iter().any(|requirement| matches!(
        requirement,
        PlanRequirement::Unsupported { reason, .. }
            if reason.contains("matching source and target dialects")
    )));

    let unsafe_source = [SchemaObjectSnapshot::type_definition(
        Some("public"),
        "mood",
        "CREATE TYPE public.mood AS ENUM ('happy'); DROP TABLE users",
    )];
    let plan = build_type_migration_plan_with_components(
        &unsafe_source,
        &[],
        "postgresql",
        "postgresql",
        false,
        &TestRenderer,
        &TestCapabilities { replace: true },
    );
    assert!(plan.statements.is_empty());
    assert!(!plan.requirements.is_empty());
}

#[test]
fn test_tester_schema_object_converters_reject_incompatible_catalog_kinds() {
    let view = SchemaObjectSnapshot::view(Some("public"), "orders_view", "SELECT 1");
    assert!(view.as_migration_routine().is_err());
    assert!(view.as_migration_trigger().is_err());
    assert!(view.as_migration_sequence().is_err());
    assert!(view.as_migration_type().is_err());

    let mut trigger_without_target = SchemaObjectSnapshot::trigger(
        Some("public"),
        "orders_audit",
        Some("public"),
        "orders",
        "CREATE TRIGGER orders_audit AFTER INSERT ON orders EXECUTE FUNCTION audit_row()",
    );
    trigger_without_target.target_name = None;
    assert!(trigger_without_target
        .as_migration_trigger()
        .unwrap_err()
        .contains("target relation is missing"));
}

#[test]
fn test_tester_object_plan_entry_points_fail_closed_without_a_registered_driver() {
    let source = [SchemaObjectSnapshot::view(None, "v", "SELECT 1")];
    let plans = [
        build_view_migration_plan(&source, &[], "postgresql", "unknown_test_driver", false),
        build_routine_trigger_migration_plan(
            &[],
            &[],
            "postgresql",
            "unknown_test_driver",
            false,
        ),
        build_sequence_migration_plan(&[], &[], "postgresql", "unknown_test_driver", false),
        build_type_migration_plan(&[], &[], "postgresql", "unknown_test_driver", false),
    ];

    for plan in plans {
        assert!(plan.statements.is_empty());
        assert!(matches!(
            plan.requirements.as_slice(),
            [PlanRequirement::Unsupported { reason, .. }]
                if reason.contains("No registered driver")
        ));
    }
}

#[test]
fn test_tester_object_planners_reject_wrong_kinds_duplicates_and_missing_identity_fields() {
    let mut table_as_view = SchemaObjectSnapshot::view(None, "not_a_view", "SELECT 1");
    table_as_view.kind = ObjectKind::Table;
    let blank_view = SchemaObjectSnapshot::view(Some("public"), "  ", "SELECT 1");
    let duplicate_view =
        SchemaObjectSnapshot::view(Some("public"), "duplicate_view", "SELECT 1");
    let view_plan = build_view_migration_plan_with_components(
        &[
            table_as_view.clone(),
            blank_view.clone(),
            duplicate_view.clone(),
            duplicate_view,
        ],
        &[table_as_view, blank_view],
        "postgresql",
        "postgresql",
        false,
        &TestRenderer,
        &TestCapabilities { replace: true },
    );
    assert!(view_plan.requirements.iter().any(|requirement| matches!(
        requirement,
        PlanRequirement::Unsupported { reason, .. }
            if reason.contains("duplicate view identities")
    )));

    let unsupported_routine = SchemaObjectSnapshot::view(None, "not_a_routine", "SELECT 1");
    let blank_routine = routine(
        ObjectKind::Function,
        " ",
        "CREATE FUNCTION blank_name() RETURNS integer AS $$ SELECT 1 $$",
    );
    let mut trigger_without_relation = SchemaObjectSnapshot::trigger(
        Some("public"),
        "orders_audit",
        Some("public"),
        "orders",
        "CREATE TRIGGER orders_audit AFTER INSERT ON orders EXECUTE FUNCTION audit_row()",
    );
    trigger_without_relation.target_name = None;
    let duplicate_routine = routine(
        ObjectKind::Function,
        "sync_order",
        "CREATE FUNCTION sync_order(integer) RETURNS integer AS $$ SELECT 1 $$",
    );
    let routine_plan = build_routine_trigger_migration_plan_with_components(
        &[
            unsupported_routine,
            blank_routine,
            trigger_without_relation,
            duplicate_routine.clone(),
            duplicate_routine,
        ],
        &[],
        "postgresql",
        "postgresql",
        false,
        &TestRenderer,
        &TestCapabilities { replace: true },
    );
    let routine_requirements = format!("{:?}", routine_plan.requirements);
    assert!(routine_requirements.contains("Only functions, procedures, and triggers"));
    assert!(routine_requirements.contains("name must not be empty"));
    assert!(routine_requirements.contains("Trigger target relation is required"));
    assert!(routine_requirements.contains("duplicate routine/trigger identities"));

    let sequence = sequence("orders_id_seq", 1);
    let missing_schema = SchemaObjectSnapshot::sequence(
        None,
        "plain_seq",
        "CREATE SEQUENCE plain_seq AS bigint",
    );
    let sequence_plan = build_sequence_migration_plan_with_components(
        &[
            unsupported_sequence(),
            missing_schema,
            sequence.clone(),
            sequence,
        ],
        &[],
        "postgresql",
        "postgresql",
        false,
        &TestRenderer,
        &TestCapabilities { replace: true },
    );
    let sequence_requirements = format!("{:?}", sequence_plan.requirements);
    assert!(sequence_requirements.contains("Only sequence objects"));
    assert!(sequence_requirements.contains("schema-qualified identity is required"));
    assert!(sequence_requirements.contains("duplicate sequence identities"));

    let valid_type = SchemaObjectSnapshot::type_definition(
        Some("public"),
        "order_state",
        "CREATE TYPE public.order_state AS ENUM ('new')",
    );
    let mut wrong_type_kind = valid_type.clone();
    wrong_type_kind.kind = ObjectKind::View;
    let blank_type = SchemaObjectSnapshot::type_definition(
        Some("public"),
        " ",
        "CREATE TYPE public.unnamed AS ENUM ('new')",
    );
    let type_plan = build_type_migration_plan_with_components(
        &[wrong_type_kind, blank_type, valid_type.clone(), valid_type],
        &[],
        "postgresql",
        "postgresql",
        false,
        &TestRenderer,
        &TestCapabilities { replace: true },
    );
    let type_requirements = format!("{:?}", type_plan.requirements);
    assert!(type_requirements.contains("Only user-defined type objects"));
    assert!(type_requirements.contains("Type name must not be empty"));
    assert!(type_requirements.contains("duplicate type identities"));
}

fn unsupported_sequence() -> SchemaObjectSnapshot {
    SchemaObjectSnapshot::view(Some("public"), "not_a_sequence", "SELECT 1")
}

#[test]
fn shared_object_rendering_preserves_capability_errors_risk_and_rollback() {
    use std::sync::Mutex;

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Outcome {
        Unsupported,
        RenderError,
        MissingRollback,
        Complete,
    }

    struct RecordingComponents {
        outcome: Outcome,
        calls: Mutex<Vec<(&'static str, DriverOperation)>>,
    }

    impl MigrationCapabilities for RecordingComponents {
        fn supports(&self, operation: &DriverOperation) -> bool {
            self.calls
                .lock()
                .unwrap()
                .push(("supports", operation.clone()));
            self.outcome != Outcome::Unsupported
        }
    }

    impl MigrationRenderer for RecordingComponents {
        fn render(&self, operation: &DriverOperation) -> Result<MigrationStatement, String> {
            self.calls
                .lock()
                .unwrap()
                .push(("render", operation.clone()));
            if self.outcome == Outcome::RenderError {
                return Err("renderer refused this object".into());
            }
            let mut statement = TestRenderer.render(operation)?;
            if self.outcome == Outcome::MissingRollback {
                statement.rollback_sql = None;
            }
            Ok(statement)
        }
    }

    type BuildPlan = fn(
        &[SchemaObjectSnapshot],
        &[SchemaObjectSnapshot],
        &str,
        &str,
        bool,
        &dyn MigrationRenderer,
        &dyn MigrationCapabilities,
    ) -> SchemaDiffPlan;

    let cases: [(SchemaObjectSnapshot, BuildPlan); 5] = [
        (
            SchemaObjectSnapshot::view(Some("public"), "report", "SELECT 42"),
            build_view_migration_plan_with_components,
        ),
        (
            routine(
                ObjectKind::Function,
                "calculate_total",
                "CREATE FUNCTION calculate_total(integer) RETURNS integer AS $$ SELECT 1 $$",
            ),
            build_routine_trigger_migration_plan_with_components,
        ),
        (
            SchemaObjectSnapshot::trigger(
                Some("public"),
                "audit_insert",
                Some("public"),
                "orders",
                "CREATE TRIGGER audit_insert AFTER INSERT ON orders EXECUTE FUNCTION audit()",
            ),
            build_routine_trigger_migration_plan_with_components,
        ),
        (
            sequence("serial", 1),
            build_sequence_migration_plan_with_components,
        ),
        (
            SchemaObjectSnapshot::type_definition(
                Some("public"),
                "mood",
                "CREATE TYPE public.mood AS ENUM ('happy')",
            ),
            build_type_migration_plan_with_components,
        ),
    ];

    for (source, build) in cases {
        for outcome in [
            Outcome::Unsupported,
            Outcome::RenderError,
            Outcome::MissingRollback,
            Outcome::Complete,
        ] {
            let components = RecordingComponents {
                outcome,
                calls: Mutex::new(Vec::new()),
            };
            let plan = build(
                std::slice::from_ref(&source),
                &[],
                "postgresql",
                "postgresql",
                false,
                &components,
                &components,
            );
            let calls = components.calls.into_inner().unwrap();
            assert_eq!(calls[0].0, "supports");
            assert_eq!(
                calls.len(),
                if outcome == Outcome::Unsupported {
                    1
                } else {
                    2
                }
            );
            if calls.len() == 2 {
                assert_eq!(calls[1].0, "render");
                assert_eq!(calls[0].1, calls[1].1);
            }

            if matches!(outcome, Outcome::Unsupported | Outcome::RenderError) {
                assert!(plan.statements.is_empty());
                let expected = if outcome == Outcome::Unsupported {
                    "Operation is not supported by postgresql"
                } else {
                    "renderer refused this object"
                };
                assert!(matches!(
                    plan.requirements.as_slice(),
                    [PlanRequirement::Unsupported { reason, .. }] if reason == expected
                ));
                assert!(plan.rollback_completeness.complete);
                assert!(plan.rollback_completeness.missing.is_empty());
                continue;
            }

            assert!(plan.requirements.is_empty());
            let reference = TestRenderer.render(&calls[0].1).unwrap();
            assert_eq!(plan.statements.len(), 1);
            let actual = &plan.statements[0];
            assert_eq!(actual.sql, reference.sql);
            assert_eq!(actual.summary, reference.summary);
            assert_eq!(actual.risk, StatementRisk::Additive);
            assert!(!actual.requires_transaction);
            let complete = outcome == Outcome::Complete;
            assert_eq!(
                actual.rollback_sql,
                if complete {
                    reference.rollback_sql
                } else {
                    None
                }
            );
            assert_eq!(plan.rollback_completeness.complete, complete);
            assert_eq!(
                plan.rollback_completeness.missing,
                if complete {
                    Vec::new()
                } else {
                    vec![actual.summary.clone()]
                }
            );
        }
    }

    // The view-only definition gate must reject invalid DDL before either
    // driver component runs, and still validate unchanged catalog metadata.
    let invalid = [SchemaObjectSnapshot::view(
        Some("public"),
        "bad",
        "SELECT 1; DROP TABLE users",
    )];
    for target in [&[][..], &invalid[..]] {
        let components = RecordingComponents {
            outcome: Outcome::Complete,
            calls: Mutex::new(Vec::new()),
        };
        let result = build_view_migration_plan_with_components(
            &invalid,
            target,
            "postgresql",
            "postgresql",
            false,
            &components,
            &components,
        );
        assert!(components.calls.into_inner().unwrap().is_empty());
        assert!(result.statements.is_empty());
        assert!(!result.requirements.is_empty());
    }
}

#[test]
fn catalog_pairing_borrows_exact_identities_and_preserves_duplicate_precedence() {
    let first = SchemaObjectSnapshot::routine(
        ObjectKind::Function,
        Some("public"),
        "f",
        Some("integer"),
        "first",
    );
    let mut last = first.clone();
    last.definition = "last".into();
    let mut another_schema = first.clone();
    another_schema.schema = Some("other".into());
    let mut another_signature = first.clone();
    another_signature.signature = Some("text".into());
    let mut absent_schema = first.clone();
    absent_schema.schema = None;
    let mut empty_schema = absent_schema.clone();
    empty_schema.schema = Some(String::new());
    let trigger =
        SchemaObjectSnapshot::trigger(Some("public"), "t", Some("public"), "orders", "trigger one");
    let mut other_trigger = trigger.clone();
    other_trigger.target_name = Some("invoices".into());
    let mut invalid = first.clone();
    invalid.definition = "invalid".into();
    let source = [
        first.clone(),
        invalid.clone(),
        another_signature,
        last.clone(),
        another_schema,
        empty_schema,
        absent_schema,
        trigger,
        other_trigger,
    ];
    let target = [first.clone(), last.clone(), invalid];
    let mut requirements = Vec::new();

    let validate = |object: &SchemaObjectSnapshot, requirements: &mut Vec<PlanRequirement>| {
        if object.definition == "invalid" {
            requirements.push(PlanRequirement::Unsupported {
                operation: object.name.clone(),
                reason: "invalid definition".into(),
            });
            false
        } else {
            true
        }
    };
    let actual = catalog_pairs(
        &source,
        &target,
        "routine/trigger",
        SchemaObjectSnapshot::key,
        validate,
        &mut requirements,
    );
    assert_eq!(actual.len(), 7);
    let pair = actual.get(&last.key()).unwrap();
    assert!(std::ptr::eq(pair.0.unwrap(), &source[3]));
    assert!(std::ptr::eq(pair.1.unwrap(), &target[1]));
    let descriptions = requirements
        .iter()
        .map(|requirement| match requirement {
            PlanRequirement::Unsupported { reason, .. } => reason.as_str(),
            _ => panic!("unexpected requirement"),
        })
        .collect::<Vec<_>>();
    assert_eq!(
        descriptions,
        [
            "invalid definition",
            "Source contains duplicate routine/trigger identities",
            "Target contains duplicate routine/trigger identities",
            "invalid definition",
        ]
    );

    // The exact ordering and duplicate replacement behavior must match the
    // prior owned-key map + sorted-union algorithm, including None vs Some("").
    use std::collections::{BTreeSet, HashMap};
    let owned_key = |o: &SchemaObjectSnapshot| {
        (
            o.schema.clone(),
            o.name.clone(),
            o.signature.clone(),
            o.target_schema.clone(),
            o.target_name.clone(),
            o.kind,
        )
    };
    let build = |objects: &[SchemaObjectSnapshot]| -> HashMap<_, _> {
        objects
            .iter()
            .filter(|o| o.definition != "invalid")
            .map(|o| (owned_key(o), o.definition.clone()))
            .collect()
    };
    let source_map = build(&source);
    let target_map = build(&target);
    let keys = source_map
        .keys()
        .chain(target_map.keys())
        .cloned()
        .collect::<BTreeSet<_>>();
    let expected = keys
        .iter()
        .map(|key| {
            (
                source_map.get(key).map(String::as_str),
                target_map.get(key).map(String::as_str),
            )
        })
        .collect::<Vec<_>>();
    let observed = actual
        .values()
        .map(|(desired, current)| {
            (
                desired.map(|o| o.definition.as_str()),
                current.map(|o| o.definition.as_str()),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(observed, expected);

    // Views recognize only (schema,name), even if unexpected optional
    // metadata differs. This is the existing view planner's separate key.
    let view_a = SchemaObjectSnapshot::view(Some("public"), "v", "first");
    let mut view_b = view_a.clone();
    view_b.signature = Some("extraneous".into());
    view_b.definition = "last".into();
    let views = [view_a, view_b];
    let mut requirements = Vec::new();
    let pairs = catalog_pairs(
        &views,
        &[],
        "view",
        |o| (o.schema.as_deref(), o.name.as_str()),
        |_, _| true,
        &mut requirements,
    );
    assert_eq!(pairs.len(), 1);
    assert!(std::ptr::eq(
        pairs.values().next().unwrap().0.unwrap(),
        &views[1]
    ));
    assert!(matches!(requirements.as_slice(),
        [PlanRequirement::Unsupported { reason, .. }] if reason == "Source contains duplicate view identities"));
}
