use super::*;
use crate::migration::data_transfer::model::TableExecutionResult;

/// 迁自桌面 `commands/data_transfer/tests.rs`（B2 域刀：纯逻辑归位）。
#[test]
fn transfer_history_outcome_uses_typed_table_results() {
    let result = |outcome| TransferExecutionResult {
        tables: vec![TableExecutionResult::database(
            "source",
            "target",
            None,
            outcome,
            Some("injected table result".into()),
        )],
        partial: true,
        ..Default::default()
    };

    assert_eq!(
        rollback_history_outcome(&result(TableExecutionOutcome::Unknown)),
        "unknown"
    );
    assert_eq!(
        rollback_history_outcome(&result(TableExecutionOutcome::RolledBack)),
        "rolledBack"
    );
    assert_eq!(
        rollback_history_outcome(&result(TableExecutionOutcome::PartiallyApplied)),
        "partiallyApplied"
    );
    assert_eq!(
        rollback_history_outcome(&result(TableExecutionOutcome::NotStarted)),
        "notStarted"
    );
    assert_eq!(
        rollback_history_outcome(&TransferExecutionResult::default()),
        "notRequired"
    );
    let sql_file_partial = TransferExecutionResult {
        tables: vec![TableExecutionResult {
            source_table: "users".into(),
            target_table: "users".into(),
            rows_inserted: Some(1),
            success: false,
            error: Some("injected SQL-file failure".into()),
            outcome: None,
        }],
        partial: true,
        ..Default::default()
    };
    assert_eq!(
        rollback_history_outcome(&sql_file_partial),
        "unknown",
        "SQL-file history semantics remain outside the typed DB outcomes"
    );
    let mixed = TransferExecutionResult {
        tables: vec![
            TableExecutionResult::database(
                "committed-before-unknown",
                "committed-before-unknown",
                Some(1),
                TableExecutionOutcome::RolledBack,
                Some("confirmed rollback".into()),
            ),
            TableExecutionResult::database(
                "unknown",
                "unknown",
                None,
                TableExecutionOutcome::Unknown,
                Some("lost acknowledgement".into()),
            ),
        ],
        partial: true,
        ..Default::default()
    };
    assert_eq!(rollback_history_outcome(&mixed), "unknown");
    assert_eq!(error_history_outcome(false), "notStarted");
    assert_eq!(error_history_outcome(true), "unknown");
}
