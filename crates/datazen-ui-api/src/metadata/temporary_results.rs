//! Temporary-result invalidation rules, ported from React
//! `packages/frontend/src/lib/metadata/temporaryResults.ts` (tasklist T118).
//!
//! Temporary objects (redacted preview buffers, ad-hoc batch snapshots,
//! per-execution temp tables surfaced to the UI) are always bound to the
//! *original runtime handle* — the [`SessionHandle`] (`dbSessionId` +
//! `runtimeEpoch`) of the session they came from. They are never rebindable:
//! once the runtime epoch changes, the entry is invalid.
//!
//! Old *result* provenance ([`ResultProvenance`]: connectionId,
//! configRevision, requested target, capability snapshot) is retained for
//! audit but is marked stale once any of its identity/config/target
//! dimensions no longer matches the caller's current context. A stale
//! provenance entry may be displayed ("result from ...") but must not be
//! treated as writable or current, and any temporary result derived from it
//! is dropped.
//!
//! ## Type mirrors: where `SessionHandle` / `ResultProvenance` live
//!
//! React imports both from `@datazen/backend-client` (`types/session.ts`).
//! Both are defined once in `types::query` — the wire-faithful, aggregate-backed
//! family — and re-exported through `metadata/mod.rs` and the crate root.
//! `ResultProvenance::for_invalidation` fills the audit-only legs with neutral
//! placeholders for callers that only compare the connection / config-revision /
//! requested-target dimensions; the full nine-field shape stays the canonical
//! definition.
//!
//! ## Naming and generic decisions
//!
//! React's anonymous inline parameter object
//! `{ handle, connectionId, configRevision, target }` needs a Rust name and
//! becomes [`CurrentCallContext`] (the file's own phrase: "the *current*
//! runtime handle and current call context"); `isProvenanceCurrent`'s
//! handle-free slice becomes [`CurrentProvenanceContext`].
//!
//! [`TemporaryResult<T>`] mirrors the TS interface with an unconstrained `T`
//! — the invalidation rules never look at the payload. `readTemporaryResult`
//! returns `Option<&T>` off `Option<&TemporaryResult<T>>`: JavaScript hands
//! back the same object reference, so the port borrows instead of cloning
//! (no `T: Clone` bound to impose on hosts; clone at the call site when
//! ownership is wanted).
//!
//! serde: nothing in `temporaryResults.ts` is serialized, so these stay plain
//! structs — `identity.rs` and `batch.rs` made the same call for the
//! metadata family, while `ai_sessions` (T040) is the crate's camelCase serde
//! precedent for the DTOs that *do* cross a storage/IPC boundary. Field
//! names are snake_case throughout; a wire task derives serde with
//! `rename_all = "camelCase"` (and would first need serde on `identity.rs`'s
//! target mirrors).

use crate::types::{ExecutionTarget, ResultProvenance, SessionHandle};

/// A temporary object bound to the runtime handle (and, when known, the call
/// provenance) that produced it. React's `TemporaryResult<T>`, field for
/// field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemporaryResult<T> {
    /// The runtime handle this temporary object is bound to (origin).
    pub original_handle: SessionHandle,
    /// Provenance of the call that produced the value, when known.
    pub provenance: Option<ResultProvenance>,
    pub value: T,
}

/// React's `InvalidationReason` string-literal union: which rule fired.
///
/// The variant names map onto the literals one-to-one
/// (`RuntimeEpochChanged` ↔ `'runtimeEpochChanged'`, …).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvalidationReason {
    RuntimeEpochChanged,
    ConnectionChanged,
    ConfigRevisionChanged,
    TargetChanged,
}

/// React's `InvalidationDecision`: `valid` is true only when `reasons` is
/// empty — the list of violated rules travels with the verdict so a host can
/// report *why* a temporary result was dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidationDecision {
    pub valid: bool,
    pub reasons: Vec<InvalidationReason>,
}

/// The caller's current context: the live runtime handle plus the
/// identity/config/target coordinates the provenance rules compare against.
///
/// Named after the source's own phrase ("current runtime handle and current
/// call context"); React spells this as an anonymous inline parameter object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CurrentCallContext {
    pub handle: SessionHandle,
    pub connection_id: String,
    pub config_revision: u64,
    pub target: ExecutionTarget,
}

/// The handle-free slice of [`CurrentCallContext`] that
/// [`is_provenance_current`] judges provenance against — React's anonymous
/// `{ connectionId, configRevision, target }` parameter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CurrentProvenanceContext {
    pub connection_id: String,
    pub config_revision: u64,
    pub target: ExecutionTarget,
}

/// Decide whether a temporary result is still valid for the *current* runtime
/// handle and current call context. Returns the list of violated rules;
/// `valid` is true only when nothing changed.
///
/// The handle rule compares both fields of [`SessionHandle`] (db session and
/// epoch — either moving kills the entry). When provenance is on record, its
/// connection / config-revision / requested-target dimensions are compared
/// too: the target dimension is four-way (the target's own connectionId plus
/// the database / schema / catalog layers of its namespace).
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

/// Read a temporary result, or null when any invalidation rule fires —
/// React's `readTemporaryResult`, with `None` standing in for the `null`
/// (a missing entry *and* an invalid entry both read back `None`).
///
/// Returns a borrow of the payload rather than a clone: JavaScript hands
/// back the same object reference, so no `T: Clone` bound is imposed (see
/// the module docs). The borrow is tied to the entry reference alone — the
/// context is only read while deciding, and never held onto.
pub fn read_temporary_result<'a, T>(
    entry: Option<&'a TemporaryResult<T>>,
    current: &CurrentCallContext,
) -> Option<&'a T> {
    match entry {
        Some(entry) if check_temporary_result(entry, current).valid => Some(&entry.value),
        _ => None,
    }
}

/// Classify a provenance record as current or stale against the live context.
///
/// The target comparison is the namespace's three resolution layers
/// (database / schema / catalog); unlike the target rule above it does not
/// compare the target's own connectionId — the caller-level `connectionId`
/// comparison already covers that dimension.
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
