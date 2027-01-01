//! Metadata cache identity and isolation keys, ported from React
//! `packages/frontend/src/lib/metadata/identity.ts` (tasklist T080).
//!
//! P4 contract: metadata batches and cache entries are isolated by
//! *identity* (who requested it), *configuration* (which connection config,
//! at which revision), and *target* (which namespace/object the metadata is
//! about). Two requests that differ in any of these dimensions must never
//! share an entry, a batch, or an in-flight promise.
//!
//! The keys are `JSON.stringify`-canonical strings: a flat JSON array, no
//! whitespace, `null` for absent layers and objects, JavaScript string
//! escaping. Rust builds them through `serde_json::Value`, whose compact
//! `Display` form is byte-identical to `JSON.stringify` for these shapes —
//! both escape exactly `"`, `\` and the C0 control codes (short `\b \t \n \f
//! \r` where defined, otherwise lowercase `\u00xx`), both pass non-ASCII
//! through, both emit arrays as `,`-joined with no padding. The tests pin the
//! literal strings a real Node `JSON.stringify` produced for the same
//! inputs, so the parity is observed, not asserted.
//!
//! One number-form decision worth writing down: React's `Counter` is a
//! branded JS *number* by the time identity sees it (backend-client decodes
//! the wire's decimal string before the UI does), so the revision lands in
//! the key as a bare JSON number. Mirrored here as `u64`, which prints the
//! same digits for every value the frontend can hold — `toCounter` refuses
//! decimal strings above `Number.MAX_SAFE_INTEGER`. A `u64` above 2^53 would
//! print exact digits where JavaScript would already have rounded, which is
//! strictly more precise and unreachable from a frontend that upholds the
//! `toCounter` contract.
//!
//! Type mirrors: React imports `Counter`, `Id`, `ExecutionTarget`,
//! `NamespaceTarget` from `@datazen/backend-client`
//! (`types/identity.ts` / `types/session.ts`). The kernel has field-for-field
//! equivalents (`datazen::connection::domain::NamespaceTarget`,
//! `datazen::execution::target::{ExecutionTarget, ObjectTarget}` and the
//! `datazen::shared::id` newtypes). The native host converts kernel DTOs into the
//! shared UI contracts in `types::query`. This module re-exports them and keeps
//! the key derivation single-sourced here. `Id` mirrors as `String` and
//! `Counter` as the newtype above (see the number-form note above).
//!
//! Downstream: `lib/metadata/batch.ts` (tasklist T031) buckets through
//! [`metadata_batch_bucket`] and deduplicates through [`metadata_cache_key`]
//! with [`MetadataIdentityInput`], so it lands next to this file.

use serde_json::Value;

use crate::types::{ExecutionTarget, NamespaceTarget, ObjectTarget};

/// React's `ExecutionTarget | NamespaceTarget` union.
///
/// A bare [`NamespaceTarget`] behaves exactly like an execution target with
/// `object: null`: every key derived from either spells the same identity
/// (pinned by a test below), which is what lets a namespace-level request
/// share a batch bucket with the object-level requests inside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MetadataTarget {
    Execution(ExecutionTarget),
    Namespace(NamespaceTarget),
}

/// One metadata request's three non-target dimensions.
///
/// `connection_id` (which persistent config) and `db_session_id` (which
/// runtime session) are distinct dimensions and are never collapsed into one
/// optional field — see the ID terminology rule in `AGENTS.md`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetadataIdentityInput {
    /// Persistent connection configuration the request is issued against.
    pub connection_id: String,
    /// Revision of that configuration the request saw.
    pub config_revision: u64,
    /// Runtime session the request runs against (never persisted).
    pub db_session_id: String,
    /// Target namespace/object the metadata describes.
    pub target: MetadataTarget,
}

/// The identity/config dimensions of one metadata request, without its
/// target — React's `Omit<MetadataIdentityInput, 'target'>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetadataSessionIdentity {
    pub connection_id: String,
    pub config_revision: u64,
    pub db_session_id: String,
}

impl MetadataIdentityInput {
    /// The `Omit<…, 'target'>` projection React gets structurally for free;
    /// Rust spells it as a clone into the sibling struct.
    pub fn session_identity(&self) -> MetadataSessionIdentity {
        MetadataSessionIdentity {
            connection_id: self.connection_id.clone(),
            config_revision: self.config_revision,
            db_session_id: self.db_session_id.clone(),
        }
    }
}

/// Canonical, stable cache key isolating identity + config + target.
///
/// Byte-for-byte the string React's `metadataCacheKey` returns: the
/// identity/config/session prefix, then the namespace layers, the path
/// array, and finally `null` (no object) or the
/// `[kind, name, signature ?? null]` triple.
pub fn metadata_cache_key(input: &MetadataIdentityInput) -> String {
    let (namespace, object) = split_target(&input.target);
    let mut parts = session_parts(&input.session_identity());
    push_namespace(namespace, &mut parts);
    parts.push(object_value(object));
    array_key(parts)
}

/// Session address: identity + config + runtime session, no target.
///
/// This is the single derivation of the session-level address. Cache layers
/// that hold *per-session* state (rather than per-relation state) must
/// address it through this function so their partition boundaries match
/// [`metadata_cache_key`] exactly.
pub fn metadata_session_key(session: &MetadataSessionIdentity) -> String {
    array_key(session_parts(session))
}

/// Config-level bucket key: identity + config (no target). React's
/// `metadataConfigBucket` forwards to the session-key derivation; so does
/// this port.
pub fn metadata_config_bucket(input: &MetadataIdentityInput) -> String {
    metadata_session_key(&input.session_identity())
}

/// Batch bucket key: identity + config + target namespace, object excluded.
///
/// `batch.ts` (tasklist T031) groups queued keys by this bucket so a batch
/// never mixes targets, while object-level requests inside one bucket still
/// deduplicate by their full [`metadata_cache_key`].
pub fn metadata_batch_bucket(input: &MetadataIdentityInput) -> String {
    let (namespace, _) = split_target(&input.target);
    let mut parts = session_parts(&input.session_identity());
    push_namespace(namespace, &mut parts);
    array_key(parts)
}

/// `'namespace' in target ? target.namespace : target`, paired with
/// `'object' in target ? target.object : null` — React's union narrowing,
/// extracted once so the cache key and the batch bucket cannot disagree
/// about which half of the union they read.
fn split_target(target: &MetadataTarget) -> (&NamespaceTarget, Option<&ObjectTarget>) {
    match target {
        MetadataTarget::Execution(execution) => (&execution.namespace, execution.object.as_ref()),
        MetadataTarget::Namespace(namespace) => (namespace, None),
    }
}

/// The `[connectionId, configRevision, dbSessionId]` prefix every key
/// starts with.
fn session_parts(session: &MetadataSessionIdentity) -> Vec<Value> {
    vec![
        Value::String(session.connection_id.clone()),
        Value::Number(session.config_revision.into()),
        Value::String(session.db_session_id.clone()),
    ]
}

/// `ns.database ?? null` (and catalog/schema, and `obj.signature ?? null`):
/// absent values serialize as JSON `null`, never as the empty string.
fn opt_string(value: &Option<String>) -> Value {
    match value {
        Some(text) => Value::String(text.clone()),
        None => Value::Null,
    }
}

/// `[...ns.path]` — a fresh JSON array of the path segments, so an empty
/// path serializes as `[]` and a one-segment path is still an array.
fn path_value(path: &[String]) -> Value {
    Value::Array(
        path.iter()
            .map(|segment| Value::String(segment.clone()))
            .collect(),
    )
}

/// `obj ? [obj.kind, obj.name, obj.signature ?? null] : null`.
fn object_value(object: Option<&ObjectTarget>) -> Value {
    match object {
        Some(object) => Value::Array(vec![
            Value::String(object.kind.clone()),
            Value::String(object.name.clone()),
            opt_string(&object.signature),
        ]),
        None => Value::Null,
    }
}

/// The namespace half shared by the cache key and the batch bucket:
/// database, catalog, schema, then the path array.
fn push_namespace(namespace: &NamespaceTarget, parts: &mut Vec<Value>) {
    parts.push(opt_string(&namespace.database));
    parts.push(opt_string(&namespace.catalog));
    parts.push(opt_string(&namespace.schema));
    parts.push(path_value(&namespace.path));
}

/// `JSON.stringify(parts)` — `serde_json::Value`'s compact `Display` is that
/// canonical form; see the module docs for the byte-parity argument.
/// `Display` cannot fail, which keeps the key derivations infallible without
/// a silent fallback.
fn array_key(parts: Vec<Value>) -> String {
    Value::Array(parts).to_string()
}

#[cfg(test)]
mod tests;
