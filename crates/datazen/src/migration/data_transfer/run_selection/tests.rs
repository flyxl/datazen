use super::*;
use crate::migration::data_transfer::model::{
    Endpoint, TableExecutionOutcome, TableMapping, TransferOptions,
};

fn plan_job(source_db_session_id: String, target_db_session_id: String) -> TransferJob {
    TransferJob {
        source: Endpoint {
            db_session_id: source_db_session_id,
            database: "app".into(),
            schema: None,
        },
        target: Some(Endpoint {
            db_session_id: target_db_session_id,
            database: "app".into(),
            schema: None,
        }),
        sql_file_target: None,
        mode: TransferMode::Data,
        write_mode: WriteMode::Insert,
        tables: vec![TableMapping::auto("users")],
        options: TransferOptions::default(),
    }
}

/// 迁自桌面 `commands/data_transfer/exec.rs` 内联 tests（B2 域刀）。
#[test]
fn unknown_structure_outcome_always_stops_before_data() {
    let results = [TableExecutionResult::database(
        "first",
        "first",
        None,
        TableExecutionOutcome::Unknown,
        Some("lost DDL acknowledgement".into()),
    )];
    assert!(should_stop_after_structure_phase(
        &results, false, true, false
    ));
}

/// 迁自桌面 `commands/data_transfer/exec.rs` 内联 tests（B2 域刀）。
#[test]
fn confirmed_structure_failure_follows_continue_preference() {
    let results = [TableExecutionResult::database(
        "first",
        "first",
        Some(0),
        TableExecutionOutcome::NotStarted,
        Some("preflight rejected table".into()),
    )];
    assert!(!should_stop_after_structure_phase(
        &results, false, true, false
    ));
    assert!(should_stop_after_structure_phase(
        &results, false, true, true
    ));
    assert!(should_stop_after_structure_phase(&[], true, false, false));
}

/// 迁自桌面 `commands/data_transfer/exec.rs` 内联 tests（B2 域刀）。
#[test]
fn partially_applied_preambles_cannot_create_or_replay_resume_tokens() {
    let mut job = plan_job("source".into(), "target".into());

    assert!(supports_bounded_resume(&job));
    job.write_mode = WriteMode::TruncateInsert;
    assert!(!supports_bounded_resume(&job));
    job.write_mode = WriteMode::DropCreateInsert;
    assert!(!supports_bounded_resume(&job));
    job.write_mode = WriteMode::Insert;
    job.mode = TransferMode::StructureAndData;
    assert!(!supports_bounded_resume(&job));
}

/// 迁自桌面 `commands/data_transfer/tests.rs`（B2 域刀：纯逻辑归位）。
#[test]
fn resume_checkpoint_binds_the_effective_subselection() {
    let mut job = plan_job("source".into(), "target".into());
    job.tables.push(TableMapping::auto("orders"));
    let selection = TransferRunSelection {
        source_tables: Some(vec!["orders".into()]),
    };
    assert_eq!(selected_source_tables(&job, &selection), vec!["orders"]);
}
