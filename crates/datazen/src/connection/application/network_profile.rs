//! Map the existing HTTP ProfileDraft to the executable ConnectionConfig.
//!
//! This first provisioning slice admits explicit direct-network profiles only.
//! Unsupported/opaque routing or credentials must not become a silently
//! different executable connection, and no physical file path is inferred.

use datazen_driver_api::{ConnectionConfig, SslMode};
use serde_json::Value;

use crate::connection::ProfileDraft;
use crate::shared::error::ApiError;

const BAD_PROFILE: &str = "A valid direct network connection profile is required.";
const UNSUPPORTED_OPTIONS: &str = "This connection form does not support the supplied options.";

fn invalid() -> ApiError {
    ApiError::invalid_argument(BAD_PROFILE)
}

pub fn validate_direct_network_draft(draft: &ProfileDraft) -> Result<(), ApiError> {
    if draft.name.trim().is_empty() {
        return Err(invalid());
    }
    validate_direct_network_endpoint(draft)
}

fn validate_direct_network_endpoint(draft: &ProfileDraft) -> Result<(), ApiError> {
    if draft.driver_id.trim().is_empty()
        || draft.initial_namespace.catalog.is_some()
        || !draft.initial_namespace.path.is_empty()
        || draft
            .initial_namespace
            .database
            .as_deref()
            .is_some_and(|v| v.trim().is_empty())
        || draft
            .initial_namespace
            .schema
            .as_deref()
            .is_some_and(|v| v.trim().is_empty())
    {
        return Err(invalid());
    }
    let host = draft
        .public_options
        .get("host")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?;
    validate_network_host(host)?;
    for (key, value) in &draft.public_options {
        match key.as_str() {
            "host" => (),
            "port"
                if value.is_null()
                    || value
                        .as_u64()
                        .is_some_and(|v| (1..=u16::MAX as u64).contains(&v)) =>
            {
                ()
            }
            "username" if value.is_null() || value.as_str().is_some() => (),
            "sslMode" if serde_json::from_value::<SslMode>(value.clone()).is_ok() => (),
            _ => return Err(ApiError::invalid_argument(UNSUPPORTED_OPTIONS)),
        }
    }
    if draft
        .credentials
        .as_ref()
        .is_some_and(|credentials| credentials.keys().any(|key| key != "password"))
    {
        return Err(ApiError::invalid_argument(UNSUPPORTED_OPTIONS));
    }
    Ok(())
}

// Public options have a separate numeric port; never interpret a host as a URL,
// host:port pair, userinfo, or an escaped/zone-qualified address.
fn validate_network_host(host: &str) -> Result<&str, ApiError> {
    let unbracketed = host
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .unwrap_or(host);
    if unbracketed.parse::<std::net::Ipv6Addr>().is_ok() {
        return Ok(unbracketed);
    }
    if host.is_empty()
        || !host
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return Err(invalid());
    }
    Ok(unbracketed)
}

pub fn direct_network_config(
    draft: &ProfileDraft,
    id: String,
) -> Result<ConnectionConfig, ApiError> {
    validate_direct_network_draft(draft)?;
    network_config_fields(draft, id)
}

/// Same direct-network input contract as a saved profile, except that testing
/// does not require a display name or persist a profile. The supplied id is
/// the unique identity of this temporary configuration, not a catalog id.
pub fn direct_network_probe_config(
    draft: &ProfileDraft,
    transient_id: String,
) -> Result<ConnectionConfig, ApiError> {
    validate_direct_network_endpoint(draft)?;
    let mut config = network_config_fields(draft, transient_id)?;
    config.connection_timeout = 4;
    config.max_pool_size = 1;
    config.read_only = true;
    Ok(config)
}

fn network_config_fields(draft: &ProfileDraft, id: String) -> Result<ConnectionConfig, ApiError> {
    // Decode the open HTTP options at the boundary into the same existing
    // driver configuration (including its existing defaults). The executable
    // config is not a second wire/store DTO.
    let mut fields: serde_json::Map<String, Value> =
        draft.public_options.clone().into_iter().collect();
    let host = draft
        .public_options
        .get("host")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?;
    fields.insert(
        "host".into(),
        Value::String(validate_network_host(host)?.into()),
    );
    fields.insert("id".into(), Value::String(id));
    fields.insert("name".into(), Value::String(draft.name.clone()));
    fields.insert(
        "databaseType".into(),
        Value::String(draft.driver_id.clone()),
    );
    fields.insert(
        "database".into(),
        draft
            .initial_namespace
            .database
            .clone()
            .map_or(Value::Null, Value::String),
    );
    fields.insert(
        "schema".into(),
        draft
            .initial_namespace
            .schema
            .clone()
            .map_or(Value::Null, Value::String),
    );
    fields.insert(
        "password".into(),
        draft
            .credentials
            .as_ref()
            .and_then(|v| v.get("password"))
            .cloned()
            .map_or(Value::Null, Value::String),
    );
    serde_json::from_value(Value::Object(fields)).map_err(|_| invalid())
}

#[cfg(test)]
mod tests;
