//! Independent drafts for typed Native profile creation. The caller supplies
//! no source ID. Never read another profile to complete omitted fields.
use datazen::connection::dto::ProfileDraft;
use datazen::shared::error::PortError;
use datazen_driver_api::ConnectionConfig;
use serde_json::{json, Value};

pub(super) fn config_from_draft(
    draft: ProfileDraft,
    id: uuid::Uuid,
) -> Result<ConnectionConfig, PortError> {
    let invalid =
        || PortError::BackendUnavailable("unsupported or invalid new profile fields".into());
    if draft.initial_namespace.catalog.is_some()
        || !draft.initial_namespace.path.is_empty()
        || draft.name.trim().is_empty()
        || draft.driver_id.trim().is_empty()
    {
        return Err(invalid());
    }
    let mut fields = json!({
        "id": id.to_string(), "databaseType": draft.driver_id, "name": draft.name,
        "database": draft.initial_namespace.database, "schema": draft.initial_namespace.schema
    });
    for (key, value) in draft.public_options {
        // Same limited flat option vocabulary as Desktop's typed create.
        // Reject unsupported routes rather than silently downgrading transport.
        if !matches!(
            key.as_str(),
            "host"
                | "port"
                | "username"
                | "sslMode"
                | "connectionTimeout"
                | "maxPoolSize"
                | "readOnly"
        ) {
            return Err(invalid());
        }
        fields[key.as_str()] = value;
    }
    for (key, value) in draft.credentials.unwrap_or_default() {
        if key != "password" {
            return Err(invalid());
        }
        fields["password"] = Value::String(value);
    }
    serde_json::from_value(fields).map_err(|_| invalid())
}

#[cfg(test)]
mod tests;
