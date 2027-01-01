use super::*;

#[test]
fn strict_budget_keeps_the_existing_declared_cost_contract() {
    use ConnectionCostPolicy::*;
    let bounded = |n| PoolBounded {
        max_physical_connections: n,
    };
    let conservative = |n, cap| DeclaredConservative {
        declared_cost: n,
        hard_cap: cap,
    };
    for (policy, expected) in [
        (bounded(0), None),
        (bounded(1), Some(1)),
        (bounded(8), Some(8)),
        (conservative(0, None), None),
        (conservative(5, None), Some(5)),
        (conservative(5, Some(5)), Some(5)),
        (conservative(5, Some(6)), Some(5)),
        (conservative(5, Some(4)), None),
        (RefusedUnderStrictBudget, None),
    ] {
        let result = connection_cost(policy, BudgetMode::Strict).map_err(ProviderError::from);
        match expected {
            Some(cost) => assert_eq!(result.unwrap(), cost),
            None => assert!(matches!(
                result,
                Err(ProviderError::ResourceBusy(
                    "driver connection cost refused under strict budget"
                ))
            )),
        }
    }
}

#[test]
fn unlimited_budget_keeps_legacy_desktop_costs_without_coercing_strict_mode() {
    use ConnectionCostPolicy::*;
    for (policy, expected) in [
        (
            PoolBounded {
                max_physical_connections: 0,
            },
            1,
        ),
        (
            PoolBounded {
                max_physical_connections: 8,
            },
            8,
        ),
        (
            DeclaredConservative {
                declared_cost: 0,
                hard_cap: None,
            },
            1,
        ),
        (
            DeclaredConservative {
                declared_cost: 5,
                hard_cap: Some(2),
            },
            5,
        ),
        (RefusedUnderStrictBudget, 1),
    ] {
        assert_eq!(
            connection_cost(policy, BudgetMode::Unlimited).unwrap(),
            expected
        );
    }
}

#[test]
fn acquisition_error_retains_typed_authentication_until_boundary_without_debug_secrets() {
    use datazen_driver_api::DriverError;

    let sentinel = "password=synthetic-secret".to_owned();
    let error = AcquisitionError::Resource(dr::ResourceError::Driver(
        DriverError::AuthenticationFailed(sentinel.clone()),
    ));
    assert!(!format!("{error:?}").contains(&sentinel));
    assert!(matches!(
        error,
        AcquisitionError::Resource(dr::ResourceError::Driver(
            DriverError::AuthenticationFailed(ref reason)
        )) if reason == &sentinel
    ));

    // Runtime open still exposes exactly its previous mapped error. Do not
    // accidentally classify a driver refusal as a new auth/session exception.
    assert!(matches!(
        ProviderError::from(AcquisitionError::Resource(dr::ResourceError::Driver(
            DriverError::ConnectionTimeout
        ))),
        ProviderError::Timeout("driver operation timed out")
    ));
    assert!(matches!(
        ProviderError::from(AcquisitionError::StrictBudgetRefused),
        ProviderError::ResourceBusy("driver connection cost refused under strict budget")
    ));
}
