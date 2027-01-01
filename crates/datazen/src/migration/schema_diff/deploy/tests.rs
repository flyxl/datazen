use super::*;
use crate::migration::schema_diff::types::{
    PlanStatement, RollbackCompleteness, StatementRisk,
};
use std::sync::Mutex;

struct ScriptedExecutor {
    outcomes: Mutex<Vec<Result<(), String>>>,
    log: Mutex<Vec<String>>,
    control_failure: Option<&'static str>,
}

impl ScriptedExecutor {
    fn new(outcomes: Vec<Result<(), String>>) -> Self {
        Self {
            outcomes: Mutex::new(outcomes),
            log: Mutex::new(vec![]),
            control_failure: None,
        }
    }
}

#[async_trait::async_trait]
impl StatementExecutor for ScriptedExecutor {
    async fn exec(&self, sql: &str) -> Result<(), String> {
        self.log.lock().unwrap().push(sql.to_string());
        if self.control_failure == Some(sql) {
            return Err("connection lost".into());
        }
        if sql == "BEGIN" || sql == "COMMIT" || sql == "ROLLBACK" {
            return Ok(());
        }
        let mut outcomes = self.outcomes.lock().unwrap();
        if outcomes.is_empty() {
            return Ok(());
        }
        outcomes.remove(0)
    }
}

fn plan_with(dialect: &str, n_ok: usize) -> SchemaDiffPlan {
    let statements = (0..n_ok)
        .map(|i| PlanStatement {
            sql: format!("SQL_{i}"),
            risk: StatementRisk::Additive,
            rollback_sql: Some(format!("RB_{i}")),
            summary: format!("s{i}"),
            requires_transaction: false,
        })
        .collect();
    SchemaDiffPlan {
        plan_id: None,
        table: "t".into(),
        tables: vec!["t".into()],
        source_dialect: dialect.into(),
        target_dialect: dialect.into(),
        same_dialect: true,
        statements,
        warnings: vec![],
        rollback_completeness: RollbackCompleteness {
            complete: true,
            missing: vec![],
        },
        requirements: vec![],
        type_suggestions: vec![],
        expected_target_schemas: vec![],
    }
}

#[tokio::test]
async fn all_ok_committed() {
    let plan = plan_with("postgresql", 3);
    let exec = ScriptedExecutor::new(vec![Ok(()), Ok(()), Ok(())]);
    let result = run_deploy_with_executor(
        &exec,
        &plan,
        &DeployOptions {
            use_transaction: true,
            stop_on_error: true,
        },
        DdlAtomicity::Transactional,
        None,
    )
    .await;
    assert_eq!(result.status, DeployStatus::Committed);
    assert_eq!(result.executed_count, 3);
}

#[tokio::test]
async fn required_transaction_is_enforced_before_any_statement() {
    let mut plan = plan_with("sqlite", 2);
    plan.statements[0].requires_transaction = true;
    let exec = ScriptedExecutor::new(vec![Ok(()), Ok(())]);
    let result = run_deploy_with_executor(
        &exec,
        &plan,
        &DeployOptions {
            use_transaction: false,
            stop_on_error: true,
        },
        DdlAtomicity::Transactional,
        None,
    )
    .await;

    assert_eq!(result.status, DeployStatus::Failed);
    assert_eq!(result.executed_count, 0);
    assert!(exec.log.lock().unwrap().is_empty());
}

#[tokio::test]
async fn mid_fail_without_tx_is_mixed() {
    let plan = plan_with("mysql", 3);
    let exec = ScriptedExecutor::new(vec![Ok(()), Ok(()), Err("boom".into())]);
    let result = run_deploy_with_executor(
        &exec,
        &plan,
        &DeployOptions {
            use_transaction: true, // ignored for mysql
            stop_on_error: true,
        },
        DdlAtomicity::AutoCommitPerStatement,
        None,
    )
    .await;
    assert_eq!(result.status, DeployStatus::Mixed);
    assert_eq!(result.executed_count, 2);
}

#[tokio::test]
async fn postgres_tx_rollback_on_fail() {
    let plan = plan_with("postgresql", 3);
    let exec = ScriptedExecutor::new(vec![Ok(()), Err("fail".into())]);
    let result = run_deploy_with_executor(
        &exec,
        &plan,
        &DeployOptions {
            use_transaction: true,
            stop_on_error: true,
        },
        DdlAtomicity::Transactional,
        None,
    )
    .await;
    assert_eq!(result.status, DeployStatus::RolledBack);
    assert_eq!(result.executed_count, 0);
    let log = exec.log.lock().unwrap();
    assert!(log.iter().any(|s| s == "ROLLBACK"));
}

#[tokio::test]
async fn cancel_during_deploy_rolls_back_pg() {
    let plan = plan_with("postgresql", 5);
    let exec = ScriptedExecutor::new(vec![Ok(()), Ok(()), Ok(()), Ok(()), Ok(())]);
    let flag = AtomicBool::new(false);
    flag.store(true, Ordering::SeqCst);

    let result = run_deploy_with_executor(
        &exec,
        &plan,
        &DeployOptions::default(),
        DdlAtomicity::Transactional,
        Some(&flag),
    )
    .await;
    assert_eq!(result.status, DeployStatus::Cancelled);
    let log = exec.log.lock().unwrap();
    assert!(log.iter().any(|s| s == "ROLLBACK"));
}
#[tokio::test]
async fn transaction_control_errors_never_claim_rollback_or_known_commit() {
    for command in ["COMMIT", "ROLLBACK"] {
        let mut exec = ScriptedExecutor::new(if command == "COMMIT" {
            vec![Ok(())]
        } else {
            vec![Err("DDL error".into())]
        });
        exec.control_failure = Some(command);
        let result = run_deploy_with_executor(
            &exec,
            &plan_with("postgresql", 1),
            &DeployOptions::default(),
            DdlAtomicity::Transactional,
            None,
        )
        .await;
        assert_eq!(result.status, DeployStatus::Unknown);
        assert!(result.errors.iter().any(|e| e.contains(command)));
    }
}
#[tokio::test]
async fn cancellation_rollback_failure_is_unknown() {
    let mut exec = ScriptedExecutor::new(vec![]);
    exec.control_failure = Some("ROLLBACK");
    let flag = AtomicBool::new(true);
    let result = run_deploy_with_executor(
        &exec,
        &plan_with("postgresql", 1),
        &DeployOptions::default(),
        DdlAtomicity::Transactional,
        Some(&flag),
    )
    .await;
    assert_eq!(result.status, DeployStatus::Unknown);
}
