//! Read-only observations from the database and namespace of an uncertain run.

use std::time::Duration;

use datazen::history::migration_run::TransferInsertRecoveryPlan;
use datazen::history::MigrationRunRecord;
use datazen::migration::data_transfer::model::{TransferMode, WriteMode};
use datazen::migration::data_transfer::recordset::{
    count_scoped_rows_sql, parse_scoped_row_count, SourceScope,
};
use datazen_driver_api::{ConnectionHandle, TransactionReceiptStatus};
use datazen_ui_api::native_database_transfer::PlanRequest;

use super::plan::{Prepared, Sides};
use crate::history::UNCONFIRMED_TRANSFER_TARGET;

pub(super) fn can_review_recovery(run: &MigrationRunRecord) -> bool {
    run.outcome == "unknown"
        || (run.outcome == "pending"
            && run
                .transfer_recovery_scope
                .as_ref()
                .and_then(|scope| scope.writer_epoch.as_deref())
                .zip(crate::profile_archive::process_writer_epoch())
                .is_some_and(|(before, after)| before != after))
}

pub(super) fn insert_plan(
    prepared: &Prepared,
    request: &PlanRequest,
) -> Result<Option<TransferInsertRecoveryPlan>, String> {
    if prepared.job.mode != TransferMode::Data
        || prepared.job.write_mode != WriteMode::Insert
        || !prepared.preview.ddl.is_empty()
    {
        return Ok(None);
    }
    let source = &prepared.job.source;
    let source_scope_digest = super::super::transfer_support::fingerprint(&(
        &request.source.identity,
        &source.database,
        &source.schema,
    ))?;
    Ok(Some(TransferInsertRecoveryPlan {
        fingerprint: prepared.fingerprint.clone(),
        source_scope_digest,
        target_tables: prepared
            .job
            .tables
            .iter()
            .map(|table| table.target_table.clone())
            .collect(),
    }))
}

pub(super) async fn inspect(
    sides: &Sides,
    handle: &ConnectionHandle,
    run: &MigrationRunRecord,
) -> (String, Option<Vec<usize>>) {
    let Some(scope) = run.transfer_recovery_scope.as_ref().filter(|scope| {
        run.outcome == "unknown"
            || (run.outcome == "pending"
                && (!scope.receipts.is_empty() || scope.journals_all_commits))
    }) else {
        return (UNCONFIRMED_TRANSFER_TARGET.into(), None);
    };
    let endpoint = sides.target_endpoint(handle);
    if endpoint.database != scope.database || endpoint.schema != scope.schema {
        return (UNCONFIRMED_TRANSFER_TARGET.into(), None);
    }
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    let driver = sides.target_driver();
    let mut receipts = Vec::new();
    let mut candidates: Vec<_> = scope.receipts.iter().collect();
    candidates
        .sort_by_key(|(ordinal, _)| !scope.unknown_tables.iter().any(|(id, _)| id == ordinal));
    let receipt_limit = scope
        .insert_plan
        .as_ref()
        .map_or(8, |plan| plan.target_tables.len().max(8));
    for (ordinal, receipt) in candidates.into_iter().take(receipt_limit) {
        let Some(receipt) = receipt.as_deref() else {
            continue;
        };
        let status = match tokio::time::timeout_at(
            deadline,
            driver.inspect_transaction_receipt(handle, receipt),
        )
        .await
        {
            Ok(Ok(TransactionReceiptStatus::Unavailable) | Err(_)) => continue,
            Ok(Ok(status)) => status,
            Err(_) => break,
        };
        receipts.push((*ordinal, status));
    }
    let unrestricted = SourceScope {
        where_sql: None,
        recordset_sql: None,
        params: Vec::new(),
        count_params: Vec::new(),
    };
    let mut observations = Vec::new();
    for (ordinal, table) in scope
        .unknown_tables
        .iter()
        .filter(|(ordinal, _)| {
            run.outcome == "unknown" || scope.receipts.iter().any(|(id, _)| id == ordinal)
        })
        .take(8)
    {
        let sql = count_scoped_rows_sql(driver, &endpoint, table, &unrestricted);
        let result =
            match tokio::time::timeout_at(deadline, driver.query_with_params(handle, &sql, &[]))
                .await
            {
                Ok(Ok(result)) => result,
                Ok(Err(_)) => continue,
                Err(_) => break,
            };
        let value = result
            .rows
            .first()
            .and_then(|row| row.first())
            .and_then(Option::as_ref);
        if let Ok(count) = parse_scoped_row_count(value, None) {
            observations.push(format!("#{ordinal}: {count}"));
        }
    }
    let mut message = String::from(UNCONFIRMED_TRANSFER_TARGET);
    if run.outcome == "pending" {
        message.push_str("\nThe run has no final record. These observations do not establish its overall outcome.");
    }
    if !receipts.is_empty() {
        let mut displayed: Vec<_> = receipts.iter().take(8).collect();
        displayed.sort_unstable_by_key(|(ordinal, _)| *ordinal);
        let statuses: Vec<_> = displayed
            .into_iter()
            .map(|(ordinal, status)| {
                let label = match status {
                    TransactionReceiptStatus::Committed => "committed",
                    TransactionReceiptStatus::Aborted => "aborted",
                    TransactionReceiptStatus::InProgress => "in progress",
                    TransactionReceiptStatus::Unavailable => "unavailable",
                };
                format!("#{ordinal}: {label}")
            })
            .collect();
        message.push_str(&format!(
            "\nServer transaction status: {}. These receipts cover the data transactions.",
            statuses.join(", ")
        ));
    }
    if !observations.is_empty() {
        message.push_str(&format!(
            "\nRead-only target row counts: {}.",
            observations.join(", ")
        ));
        if observations.len() < scope.unknown_tables.len() {
            message.push_str(" Some unresolved tables could not be counted.");
        }
        message.push_str(" Row totals alone cannot confirm the previous commit.");
    }
    receipts.sort_unstable_by_key(|(ordinal, _)| *ordinal);
    let without_commit = if scope.journals_all_commits && can_review_recovery(run) {
        let journaled: std::collections::HashSet<_> =
            scope.receipts.iter().map(|(ordinal, _)| *ordinal).collect();
        let table_count = scope
            .insert_plan
            .as_ref()
            .map_or(0, |plan| plan.target_tables.len());
        (1..=table_count)
            .filter(|ordinal| !journaled.contains(ordinal))
            .collect()
    } else if run.outcome == "unknown" {
        scope.not_started.clone()
    } else {
        Vec::new()
    };
    let remaining = scope
        .insert_plan
        .as_ref()
        .and_then(|plan| verified_remaining_tables(plan, &receipts, &without_commit));
    if let Some(remaining) = &remaining {
        let tables: Vec<_> = remaining
            .iter()
            .map(|ordinal| format!("#{ordinal}"))
            .collect();
        let description = if without_commit.is_empty() {
            "All reviewed data transactions have a final server status. Rolled-back table ordinals"
        } else {
            "Recovery can review the tables that rolled back or did not reach commit. Table ordinals"
        };
        message.push_str(&format!("\n{description}: {}.", tables.join(", ")));
    }
    (message, remaining)
}

fn verified_remaining_tables(
    plan: &TransferInsertRecoveryPlan,
    receipts: &[(usize, TransactionReceiptStatus)],
    not_started: &[usize],
) -> Option<Vec<usize>> {
    if plan.target_tables.len() != receipts.len() + not_started.len() {
        return None;
    }
    let mut remaining = Vec::new();
    let mut receipts = receipts.iter().peekable();
    let mut not_started = not_started.iter().copied().peekable();
    for ordinal in 1..=plan.target_tables.len() {
        if not_started.next_if_eq(&ordinal).is_some() {
            remaining.push(ordinal);
            continue;
        }
        let (_, status) = receipts.next_if(|(id, _)| *id == ordinal)?;
        match status {
            TransactionReceiptStatus::Aborted => remaining.push(ordinal),
            TransactionReceiptStatus::Committed => (),
            _ => return None,
        }
    }
    (!remaining.is_empty()).then_some(remaining)
}

#[cfg(test)]
mod tests {
    use super::*;
    use TransactionReceiptStatus::{Aborted, Committed, InProgress};

    #[test]
    fn remaining_tables_require_a_verdict_for_every_ordinal() {
        let plan = TransferInsertRecoveryPlan {
            fingerprint: "plan".into(),
            source_scope_digest: "source".into(),
            target_tables: vec!["first".into(), "second".into(), "third".into()],
        };
        let receipts = [(1, Committed), (2, Aborted)];
        assert_eq!(
            verified_remaining_tables(&plan, &receipts, &[3]),
            Some(vec![2, 3])
        );
        assert_eq!(verified_remaining_tables(&plan, &receipts, &[]), None);
        assert_eq!(verified_remaining_tables(&plan, &receipts, &[2]), None);
        assert_eq!(
            verified_remaining_tables(&plan, &[(1, Committed), (2, InProgress)], &[3]),
            None
        );
    }
}
