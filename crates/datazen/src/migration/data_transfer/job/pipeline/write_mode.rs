//! Transactional write-mode preambles for the bounded data pipeline.

use crate::jobs::job::CommitBoundary;
use crate::migration::data_transfer::error::TransferError;
use crate::migration::data_transfer::job::checkpoint::commit_boundary;

use super::{payload_digest, BoundedPipelineContext};

pub(super) enum EmptyTruncateOutcome {
    Committed(CommitBoundary),
    Cancelled {
        transaction_started: bool,
    },
    Failed {
        transaction_started: bool,
        reason: String,
    },
    Unknown(String),
}

pub(super) fn truncate_statement(
    context: &BoundedPipelineContext<'_>,
) -> Result<String, TransferError> {
    let target = context.job.database_target()?;
    let driver_type = context.target_driver.driver_type();
    let relation = datazen_driver_api::sql_identifiers::qualify_relation_sql(
        &driver_type,
        Some(&target.database),
        target.normalized_schema(),
        &context.table.target_table,
        context.target_driver.quote_char(),
    );
    Ok(crate::migration::data_transfer::execute::build_truncate_sql_ref(&relation))
}

pub(super) async fn apply_empty_table_truncate(
    context: &mut BoundedPipelineContext<'_>,
    statement: &str,
    source_fingerprint: &str,
) -> EmptyTruncateOutcome {
    if context
        .cancelled
        .as_ref()
        .is_some_and(|cancelled| cancelled.load(std::sync::atomic::Ordering::SeqCst))
    {
        return EmptyTruncateOutcome::Cancelled {
            transaction_started: false,
        };
    }

    let transaction = match context
        .target_driver
        .begin_transaction(context.target_handle)
        .await
    {
        Ok(transaction) => transaction,
        Err(error) => {
            return EmptyTruncateOutcome::Failed {
                transaction_started: false,
                reason: format!("cannot start target truncate transaction: {error}"),
            };
        }
    };
    if let Some(write_started) = context.write_started {
        write_started.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    if let Err(error) = context
        .target_driver
        .execute(context.target_handle, statement)
        .await
    {
        return match context.target_driver.rollback(transaction).await {
            Ok(()) => EmptyTruncateOutcome::Failed {
                transaction_started: true,
                reason: format!("target truncate failed: {error}"),
            },
            Err(rollback_error) => EmptyTruncateOutcome::Unknown(format!(
                "target truncate failed and rollback outcome is UNKNOWN: {error}; {rollback_error}"
            )),
        };
    }

    if context
        .cancelled
        .as_ref()
        .is_some_and(|cancelled| cancelled.load(std::sync::atomic::Ordering::SeqCst))
    {
        return match context.target_driver.rollback(transaction).await {
            Ok(()) => EmptyTruncateOutcome::Cancelled {
                transaction_started: true,
            },
            Err(error) => EmptyTruncateOutcome::Unknown(format!(
                "cancelled after target truncate, but rollback outcome is UNKNOWN: {error}"
            )),
        };
    }

    if let Err(error) = context.target_driver.commit(transaction).await {
        return EmptyTruncateOutcome::Unknown(format!(
            "target truncate commit outcome is UNKNOWN: {error}"
        ));
    }

    EmptyTruncateOutcome::Committed(commit_boundary(
        context.clock,
        "data",
        &format!("{}#truncate", context.table.source_table),
        &payload_digest(&[], true),
        0,
        "target-truncate-ack",
        &format!("sha256:{source_fingerprint}"),
        None,
    ))
}
