//! Shared resource acquisition for the desktop and HTTP runtime backends.
//! Both use the same driver-described scope and initialization requirements.
//! Their deployment's budget policy remains explicit.

use super::{connection::ProviderError, driver_mapping};
use datazen_driver_api::resource::{self as dr, ConnectionCostPolicy};
use std::sync::Arc;

/// Whether the deployment requires a provable physical connection budget.
#[derive(Clone, Copy)]
pub enum BudgetMode {
    Strict,
    Unlimited,
}

/// Keep typed provider failures until the actual consumer boundary. A
/// credential probe, for example, cannot classify authentication by parsing
/// the legacy runtime's human-readable error text.
pub enum AcquisitionError {
    StrictBudgetRefused,
    Resource(dr::ResourceError),
}

impl std::fmt::Debug for AcquisitionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Provider details may contain connection strings, passwords or paths.
        f.write_str(match self {
            Self::StrictBudgetRefused => "StrictBudgetRefused",
            Self::Resource(_) => "Resource",
        })
    }
}

impl From<AcquisitionError> for ProviderError {
    fn from(error: AcquisitionError) -> Self {
        match error {
            AcquisitionError::StrictBudgetRefused => {
                Self::ResourceBusy("driver connection cost refused under strict budget")
            }
            AcquisitionError::Resource(error) => driver_mapping::error(error),
        }
    }
}

fn connection_cost(
    policy: ConnectionCostPolicy,
    mode: BudgetMode,
) -> Result<u32, AcquisitionError> {
    use ConnectionCostPolicy::*;
    let unlimited = matches!(mode, BudgetMode::Unlimited);
    match policy {
        PoolBounded {
            max_physical_connections,
        } if unlimited || max_physical_connections > 0 => Ok(max_physical_connections.max(1)),
        DeclaredConservative {
            declared_cost,
            hard_cap,
        } if unlimited
            || (declared_cost > 0 && hard_cap.is_none_or(|cap| cap >= declared_cost)) =>
        {
            Ok(declared_cost.max(1))
        }
        RefusedUnderStrictBudget if unlimited => Ok(1),
        _ => Err(AcquisitionError::StrictBudgetRefused),
    }
}

/// Describe, admit and acquire exactly once. The provider owns its physical
/// budget charge; the caller owns the resulting handle and must close it.
pub async fn acquire_described_resource(
    provider: &dyn dr::ResourceProvider,
    budget: &Arc<dyn dr::BudgetPort>,
    request: dr::DescribeResourceRequest,
    mode: BudgetMode,
) -> Result<dr::ResourceHandle, AcquisitionError> {
    let descriptor = provider
        .describe_resource(&request)
        .await
        .map_err(AcquisitionError::Resource)?;
    let max_physical_connections = connection_cost(descriptor.connection_cost_policy, mode)?;
    provider
        .acquire_resource(
            &dr::AcquireResourceRequest {
                connection_config: request.connection_config,
                target: request.target,
                scope: dr::ResourceScope {
                    purpose: request.purpose,
                    max_physical_connections,
                    holds_open_transaction: false,
                    pin_for_streaming: false,
                },
                identity_scope: request.identity_scope,
                baseline: dr::Baseline::new(descriptor.initialization_requirements),
            },
            budget,
        )
        .await
        .map_err(AcquisitionError::Resource)
}

#[cfg(test)]
mod tests;
