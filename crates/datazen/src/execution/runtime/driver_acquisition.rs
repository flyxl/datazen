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

fn connection_cost(policy: ConnectionCostPolicy, mode: BudgetMode) -> Result<u32, ProviderError> {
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
        _ => Err(ProviderError::ResourceBusy(
            "driver connection cost refused under strict budget",
        )),
    }
}

/// Describe, admit and acquire exactly once. The provider owns its physical
/// budget charge; the caller owns the resulting handle and must close it.
pub async fn acquire_described_resource(
    provider: &dyn dr::ResourceProvider,
    budget: &Arc<dyn dr::BudgetPort>,
    request: dr::DescribeResourceRequest,
    mode: BudgetMode,
) -> Result<dr::ResourceHandle, ProviderError> {
    let descriptor = provider
        .describe_resource(&request)
        .await
        .map_err(driver_mapping::error)?;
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
        .map_err(driver_mapping::error)
}

#[cfg(test)]
mod tests;
