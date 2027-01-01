//! Driver-neutral dispatch shared by the Native and Server session backends.
//! Admission, output publication and the resource owner remain the caller's
//! responsibilities; these helpers only implement the physical driver contract.
use super::{
    connection as rc, driver_mapping as map,
    registry::backend::{FinalizeHandles, HandleDisposition, ResourceCancel},
};
use datazen_driver_api::{resource as dr, session as ds, QueryExecutionId};

type DriverResult = Result<
    (
        Option<ds::ExecutionCompletion>,
        Option<ds::TransactionObservation>,
    ),
    dr::ResourceError,
>;

/// Distinguish invalid platform command options (a pre-driver refusal) from
/// the driver's result. Each host retains its existing error publication.
pub async fn execute(
    provider: &dyn dr::ResourceProvider,
    handle: &dr::ResourceHandle,
    execution: &QueryExecutionId,
    call: dr::CommandCall,
    sink: &dyn dr::ResultSink,
) -> Result<DriverResult, rc::ProviderError> {
    Ok(match call.command.as_str() {
        "platform.beginTransaction" => provider
            .begin_transaction(
                handle,
                &serde_json::from_value::<ds::TransactionOptions>(call.input).map_err(|_| {
                    rc::ProviderError::HostRejected("invalid transaction options".into())
                })?,
            )
            .await
            .map(|transaction| (None, Some(transaction))),
        "platform.commitTransaction" | "platform.rollbackTransaction" => finalize_transaction(
            provider,
            handle,
            if call.command == "platform.commitTransaction" {
                HandleDisposition::Commit
            } else {
                HandleDisposition::Rollback
            },
        )
        .await
        .map(|transaction| (None, Some(transaction))),
        _ => provider
            .execute_on_resource(handle, execution, &call, sink)
            .await
            .map(|completion| (Some(completion), None)),
    })
}

/// Callers must validate the registered resource/handle before reaching this
/// precise execution-only cancellation; the provider still decides its state.
pub async fn cancel(
    provider: &dyn dr::ResourceProvider,
    handle: &dr::ResourceHandle,
    execution: &rc::ExecutionId,
) -> Result<ResourceCancel, rc::ProviderError> {
    let receipt = provider
        .request_cancel(handle, &QueryExecutionId::new(execution.as_str()))
        .await
        .map_err(map::error)?;
    cancel_receipt(receipt)
}

fn cancel_receipt(receipt: ds::CancelReceipt) -> Result<ResourceCancel, rc::ProviderError> {
    use rc::port::CancelDisposition;
    let disposition = match receipt.disposition {
        ds::CancelDisposition::Requested => CancelDisposition::Requested,
        ds::CancelDisposition::NotRegistered => {
            return Err(rc::ProviderError::HostRejected(
                "cancel target not registered".into(),
            ))
        }
        ds::CancelDisposition::AlreadyFinished => CancelDisposition::AlreadyFinished,
        ds::CancelDisposition::Unsupported => CancelDisposition::Unsupported,
    };
    let state = receipt.state.ok_or_else(|| {
        rc::ProviderError::ProtocolError("cancel receipt lacks execution state".into())
    })?;
    Ok(ResourceCancel {
        disposition,
        state: map::state(state),
    })
}

/// A physical completion wins over a transaction receipt, and both win over
/// the caller's proven fallback (such as an independently completed catalog).
pub fn terminal(
    completion: Option<&ds::ExecutionCompletion>,
    transaction: Option<&ds::TransactionObservation>,
    fallback: ds::EffectOutcome,
) -> (rc::ExecutionState, rc::EffectOutcome) {
    let effect = completion
        .map(|c| c.effect_outcome)
        .or_else(|| transaction.and_then(|t| t.effect))
        .unwrap_or(fallback);
    let state = completion
        .map(|c| match c.completion_status {
            ds::CompletionStatus::Succeeded => rc::ExecutionState::Succeeded,
            ds::CompletionStatus::Failed { .. } => rc::ExecutionState::Failed,
            ds::CompletionStatus::Cancelled { .. } => rc::ExecutionState::Cancelled,
        })
        .unwrap_or(if effect == ds::EffectOutcome::Unknown {
            rc::ExecutionState::Failed
        } else {
            rc::ExecutionState::Succeeded
        });
    (state, map::effect(effect))
}

/// Advance the revision only for an actual context change. The same lock order
/// binds the previous observation to its monotonic revision in both hosts.
pub async fn advance_context_revision(
    revision: &tokio::sync::Mutex<u64>,
    previous: &tokio::sync::Mutex<rc::SessionContext>,
    expected: u64,
    observed: &rc::SessionContext,
) -> Result<u64, rc::ProviderError> {
    let mut revision = revision.lock().await;
    let mut previous = previous.lock().await;
    *revision = (*revision).max(expected);
    if *previous != *observed {
        *revision = revision
            .checked_add(1)
            .ok_or_else(|| rc::ProviderError::ProtocolError("context revision exhausted".into()))?;
        *previous = observed.clone();
    }
    Ok(*revision)
}

/// Validate only the exact registered handle/resource binding, identically for
/// both callers. Their physical before/after observation and quarantine rules
/// remain with the owners; no driver is asked to finalize a foreign handle.
pub fn active_transaction_handles(
    request: &FinalizeHandles,
    epoch: u64,
) -> Result<usize, rc::ProviderError> {
    let mut active = 0;
    let mut unsupported = false;
    for handle in &request.handles {
        if handle.resource_id.as_str() != request.resource_id || handle.runtime_epoch.get() != epoch
        {
            return Err(rc::ProviderError::HostRejected(
                "handle resource binding mismatch".into(),
            ));
        }
        if !handle.closed {
            active += 1;
            unsupported |= handle.kind != rc::HandleKind::Transaction;
        }
    }
    if unsupported {
        return Err(rc::ProviderError::CapabilityUnsupported);
    }
    Ok(active)
}

/// Act on the validated original resource only; the actual receipt is not
/// collapsed into a guessed finalization success.
pub async fn finalize_transaction(
    provider: &dyn dr::ResourceProvider,
    handle: &dr::ResourceHandle,
    disposition: HandleDisposition,
) -> Result<ds::TransactionObservation, dr::ResourceError> {
    match disposition {
        HandleDisposition::Commit => provider.commit_transaction(handle).await,
        HandleDisposition::Rollback => provider.rollback_transaction(handle).await,
    }
}

#[cfg(test)]
mod tests;
