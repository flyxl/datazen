
use crate::types::{ExecutionTarget, ResultProvenance, SessionHandle};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemporaryResult<T> {
    pub original_handle: SessionHandle,
    pub provenance: Option<ResultProvenance>,
    pub value: T,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvalidationReason {
    RuntimeEpochChanged,
    ConnectionChanged,
    ConfigRevisionChanged,
    TargetChanged,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidationDecision {
    pub valid: bool,
    pub reasons: Vec<InvalidationReason>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CurrentCallContext {
    pub handle: SessionHandle,
    pub connection_id: String,
    pub config_revision: u64,
    pub target: ExecutionTarget,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CurrentProvenanceContext {
    pub connection_id: String,
    pub config_revision: u64,
    pub target: ExecutionTarget,
}

pub fn check_temporary_result<T>(
    entry: &TemporaryResult<T>,
    current: &CurrentCallContext,
) -> InvalidationDecision {
    let mut reasons = Vec::new();
    if entry.original_handle.runtime_epoch != current.handle.runtime_epoch
        || entry.original_handle.db_session_id != current.handle.db_session_id
    {
        reasons.push(InvalidationReason::RuntimeEpochChanged);
    }
    if let Some(provenance) = &entry.provenance {
        if provenance.connection_id != current.connection_id {
            reasons.push(InvalidationReason::ConnectionChanged);
        }
        if provenance.config_revision.0 != current.config_revision {
            reasons.push(InvalidationReason::ConfigRevisionChanged);
        }
        let requested = &provenance.requested_target;
        let live = &current.target;
        if requested.connection_id != live.connection_id
            || requested.namespace.database != live.namespace.database
            || requested.namespace.schema != live.namespace.schema
            || requested.namespace.catalog != live.namespace.catalog
        {
            reasons.push(InvalidationReason::TargetChanged);
        }
    }
    InvalidationDecision {
        valid: reasons.is_empty(),
        reasons,
    }
}

pub fn read_temporary_result<'a, T>(
    entry: Option<&'a TemporaryResult<T>>,
    current: &CurrentCallContext,
) -> Option<&'a T> {
    match entry {
        Some(entry) if check_temporary_result(entry, current).valid => Some(&entry.value),
        _ => None,
    }
}

pub fn is_provenance_current(
    provenance: &ResultProvenance,
    current: &CurrentProvenanceContext,
) -> bool {
    if provenance.connection_id != current.connection_id {
        return false;
    }
    if provenance.config_revision.0 != current.config_revision {
        return false;
    }
    let requested = &provenance.requested_target.namespace;
    let live = &current.target.namespace;
    requested.database == live.database
        && requested.schema == live.schema
        && requested.catalog == live.catalog
}

#[cfg(test)]
mod tests;
