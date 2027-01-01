use super::{result_counts, result_summary_stats};
use crate::{i18n::t, views::data_sync::mapping_view::CompareSummaryStats};
use datazen_ui_api::{
    native_data_sync::{
        ApplyJobReceipt, ApplyResult, Comparison, DataSyncExecutionOutcome, TablePair, TableSummary,
    },
    JobState,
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
    assert!(result_counts(&result, &initial)
        .contains(&t("sync.summaryIncompatible").replace("{count}", "5")));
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

#[test]
fn mounted_compare_filters_borrow_actual_table_summaries_and_search_the_display_pair() {
    use crate::state_def::AppState;
    use rune::{col, Cx, Env, Ime, Runtime};

    let summary = |source, target, inserts, updates, deletes| TableSummary {
        table: pair(source, target),
        columns: vec!["id".into()],
        inserts,
        updates,
        deletes,
        unchanged: 800,
    };
    let mut state = AppState::default();
    state.native_transfer.formal_sync.comparison = Some(Comparison {
        plan: "fixture".into(),
        tables: vec![
            summary("Legacy Σ", "MODERN", 700, 0, 0),
            summary("Updates", "Updates", 0, 3, 0),
            summary("Deletes", "Deletes", 0, 0, 2),
            summary("Unchanged", "Unchanged", 0, 0, 0),
        ],
        incompatible: vec![pair("Drift", "Drift target")],
        default_rows: vec![],
        apply_unavailable: None,
    });
    let mut rt = Runtime::new(
        state,
        |state: &AppState, _: &mut Cx<AppState>| {
            col()
                .w_full()
                .h_full()
                .child(super::compare::compare(state, false, 900.0))
        },
        (1440.0, 900.0),
        Env::new(false, 1.0),
    );
    rt.frame(0.0);
    rt.settle_all();

    // A full authoritative result is not reconstructed from a visible page.
    // This fixture intentionally has no page rows; all three changed counts,
    // unchanged and incompatible totals must still render in the real Compare.
    for (suffix, key, count) in [
        ("inserts", "sync.summaryInserts", 700),
        ("updates", "sync.summaryUpdates", 3),
        ("deletes", "sync.summaryDeletes", 2),
        ("unchanged", "sync.summaryUnchanged", 1),
        ("incompatible", "sync.summaryIncompatible", 1),
    ] {
        let key_id = format!("data-sync-summary-{suffix}");
        let expected = t(key).replace("{count}", &count.to_string());
        assert!(
            rt.elements().iter().any(|element| !element.exiting
                && element.key.as_deref() == Some(key_id.as_str())
                && element.text.as_deref() == Some(expected.as_str())),
            "{key_id}: {expected}"
        );
    }
    assert!(rt.elements().iter().any(|element| !element.exiting
        && element.key.as_deref() == Some("data-sync-summary-title")
        && element.text.as_deref() == Some(t("sync.compareSummaryTitle").to_uppercase().as_str())));

    let visible_tables = |rt: &Runtime<AppState>| {
        rt.elements()
            .into_iter()
            .filter(|element| !element.exiting)
            .filter_map(|element| {
                element
                    .key?
                    .strip_prefix("data-sync-compare-table-")
                    .filter(|name| *name != "list")
                    .map(str::to_owned)
            })
            .collect::<Vec<_>>()
    };
    let tap = |rt: &mut Runtime<AppState>, key: &str| {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        rt.settle_all();
    };

    for (filter, expected) in [
        (
            "all",
            &["Legacy Σ", "Updates", "Deletes", "Unchanged", "Drift"][..],
        ),
        ("insert", &["Legacy Σ"][..]),
        ("update", &["Updates"][..]),
        ("delete", &["Deletes"][..]),
        ("unchanged", &["Unchanged"][..]),
        ("incompatible", &["Drift"][..]),
    ] {
        tap(&mut rt, &format!("data-sync-table-filter-{filter}"));
        assert_eq!(visible_tables(&rt), expected, "{filter}");
    }
    tap(&mut rt, "data-sync-table-filter-all");
    tap(&mut rt, "data-sync-table-search");
    rt.ime(Ime::Commit("  Σ → modern  ".into()));
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    assert_eq!(
        rt.state.native_transfer.formal_sync.table_search.text,
        "  Σ → modern  "
    );
    assert_eq!(visible_tables(&rt), ["Legacy Σ"]);
    assert!(rt
        .elements()
        .iter()
        .any(|node| { node.text.as_deref() == Some("Legacy Σ → MODERN") }));
    tap(&mut rt, "data-sync-table-filter-update");
    assert!(
        visible_tables(&rt).is_empty(),
        "search and status filter compose"
    );
}
