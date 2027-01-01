use super::{result_counts, result_summary_stats};
use crate::{i18n::t, views::data_sync::mapping_view::CompareSummaryStats};
use datazen_ui_api::{
    JobState,
    native_data_sync::{
        ApplyJobReceipt, ApplyResult, Comparison, DataSyncExecutionOutcome, TablePair, TableSummary,
    },
};

fn pair(source: &str, target: &str) -> TablePair {
    TablePair {
        source_table: source.into(),
        target_table: target.into(),
    }
}

fn result() -> ApplyResult {
    ApplyResult {
        outcome: DataSyncExecutionOutcome::PartiallyApplied,
        message: None,
        inserted: 5,
        updated: 3,
        deleted: 2,
        job: None,
        remaining: None,
    }
}

#[test]
fn borrowed_incompatible_counts_preserve_initial_duplicates_and_pair_identity() {
    let initial = [
        pair("source", "target"),
        pair("source", "target"),
        pair("a", "b"),
    ];
    let mut result = result();
    assert_eq!(
        result_summary_stats(&result, &initial),
        CompareSummaryStats {
            incompatible: 3,
            ..Default::default()
        }
    );
    let remaining = vec![
        pair("a", "b"),
        pair("source", "other"),
        pair("source", "other"),
        pair("other", "target"),
        pair("source", "target"),
    ];
    result.remaining = Some(Comparison {
        plan: "fixture".into(),
        incompatible: remaining.clone(),
        tables: vec![
            TableSummary {
                table: pair("changed", "target_changed"),
                columns: vec![],
                inserts: 2,
                updates: 1,
                deletes: 3,
                unchanged: 99,
            },
            TableSummary {
                table: pair("same", "target_same"),
                columns: vec![],
                inserts: 0,
                updates: 0,
                deletes: 0,
                unchanged: 1,
            },
        ],
        default_rows: vec![],
        apply_unavailable: None,
    });
    assert_eq!(
        result_summary_stats(&result, &initial),
        CompareSummaryStats {
            inserts: 2,
            updates: 1,
            deletes: 3,
            unchanged_tables: 1,
            incompatible: 5,
        }
    );
    assert_eq!(result.remaining.as_ref().unwrap().incompatible, remaining);
    assert!(
        result_counts(&result, &initial)
            .contains(&t("sync.summaryIncompatible").replace("{count}", "5"))
    );
}

#[test]
fn copied_result_preserves_known_zero_missing_count_and_exact_native_integer() {
    let mut result = result();
    assert_eq!(
        result_counts(&result, &[]),
        [format!("{}: 10", t("migration.verdict.committedRows"))]
    );
    for (committed, expected) in [
        (Some(0), "0"),
        (None, "—"),
        (Some(9_007_199_254_740_993), "9007199254740993"),
    ] {
        result.job = Some(ApplyJobReceipt {
            id: "job-fixture".into(),
            kind: "dataSyncApply".into(),
            state: JobState::Failed,
            committed,
            cancel_requested: false,
            state_version: Some(1),
            recovery_verdict: None,
            recovery_evidence: None,
        });
        assert_eq!(
            result_counts(&result, &[]),
            [format!(
                "{}: {expected}",
                t("migration.verdict.committedRows")
            )]
        );
    }
}
