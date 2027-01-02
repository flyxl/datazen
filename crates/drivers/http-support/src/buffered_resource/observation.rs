use datazen_driver_api::session::{
    ResourceHealth, SessionContext, SessionObservation, SessionState, TransactionObservation,
    TransactionState,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndpointLiveness {
    Answered,
    AnsweredNotUsable,
    Unreachable,
    Gone,
}

pub(super) fn no_transaction(revision: u64) -> TransactionObservation {
    TransactionObservation {
        state: TransactionState::Unsupported,
        transaction_id: None,
        effect: None,
        revision,
    }
}

fn session_state_of(liveness: EndpointLiveness) -> SessionState {
    match liveness {
        EndpointLiveness::Answered => SessionState::Ready,
        EndpointLiveness::Gone => SessionState::Lost,
        EndpointLiveness::Unreachable | EndpointLiveness::AnsweredNotUsable => {
            SessionState::Unknown
        }
    }
}

fn resource_health_of(liveness: EndpointLiveness) -> ResourceHealth {
    match liveness {
        EndpointLiveness::Answered => ResourceHealth::Healthy,
        EndpointLiveness::AnsweredNotUsable => ResourceHealth::Degraded,
        EndpointLiveness::Unreachable => ResourceHealth::Degraded,
        EndpointLiveness::Gone => ResourceHealth::Lost,
    }
}

pub(super) fn observed_session(liveness: EndpointLiveness, revision: u64) -> SessionObservation {
    SessionObservation {
        state: session_state_of(liveness),
        context: SessionContext::unobserved(),
        transaction: no_transaction(revision),
        handles: Vec::new(),
        protocol_drained: true,
        resource_health: resource_health_of(liveness),
        context_revision: revision,
    }
}
