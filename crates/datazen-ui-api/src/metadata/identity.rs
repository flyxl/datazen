
use serde_json::Value;

use crate::types::{ExecutionTarget, NamespaceTarget, ObjectTarget};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MetadataTarget {
    Execution(ExecutionTarget),
    Namespace(NamespaceTarget),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetadataIdentityInput {
    pub connection_id: String,
    pub config_revision: u64,
    pub db_session_id: String,
    pub target: MetadataTarget,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetadataSessionIdentity {
    pub connection_id: String,
    pub config_revision: u64,
    pub db_session_id: String,
}

impl MetadataIdentityInput {
    pub fn session_identity(&self) -> MetadataSessionIdentity {
        MetadataSessionIdentity {
            connection_id: self.connection_id.clone(),
            config_revision: self.config_revision,
            db_session_id: self.db_session_id.clone(),
        }
    }
}

pub fn metadata_cache_key(input: &MetadataIdentityInput) -> String {
    let (namespace, object) = split_target(&input.target);
    let mut parts = session_parts(&input.session_identity());
    push_namespace(namespace, &mut parts);
    parts.push(object_value(object));
    array_key(parts)
}

pub fn metadata_session_key(session: &MetadataSessionIdentity) -> String {
    array_key(session_parts(session))
}

pub fn metadata_config_bucket(input: &MetadataIdentityInput) -> String {
    metadata_session_key(&input.session_identity())
}

pub fn metadata_batch_bucket(input: &MetadataIdentityInput) -> String {
    let (namespace, _) = split_target(&input.target);
    let mut parts = session_parts(&input.session_identity());
    push_namespace(namespace, &mut parts);
    array_key(parts)
}

fn split_target(target: &MetadataTarget) -> (&NamespaceTarget, Option<&ObjectTarget>) {
    match target {
        MetadataTarget::Execution(execution) => (&execution.namespace, execution.object.as_ref()),
        MetadataTarget::Namespace(namespace) => (namespace, None),
    }
}

fn session_parts(session: &MetadataSessionIdentity) -> Vec<Value> {
    vec![
        Value::String(session.connection_id.clone()),
        Value::Number(session.config_revision.into()),
        Value::String(session.db_session_id.clone()),
    ]
}

fn opt_string(value: &Option<String>) -> Value {
    match value {
        Some(text) => Value::String(text.clone()),
        None => Value::Null,
    }
}

fn path_value(path: &[String]) -> Value {
    Value::Array(
        path.iter()
            .map(|segment| Value::String(segment.clone()))
            .collect(),
    )
}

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

fn push_namespace(namespace: &NamespaceTarget, parts: &mut Vec<Value>) {
    parts.push(opt_string(&namespace.database));
    parts.push(opt_string(&namespace.catalog));
    parts.push(opt_string(&namespace.schema));
    parts.push(path_value(&namespace.path));
}

fn array_key(parts: Vec<Value>) -> String {
    Value::Array(parts).to_string()
}

#[cfg(test)]
mod tests;
