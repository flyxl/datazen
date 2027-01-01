//! Authenticated one-shot Test Connection wire boundary. Only the existing
//! resource owner can observe and confirm physical close; this adapter never
//! creates a saved profile or hands a resource/session identity to the client.
use super::*;
use datazen_driver_api::{resource::ResourceError, DriverError};

fn outcome(result: Result<(), ResourceError>) -> &'static str {
    match result {
        Ok(()) => "succeeded",
        Err(ResourceError::Driver(DriverError::AuthenticationFailed(_))) => "authenticationFailed",
        Err(ResourceError::Driver(DriverError::ConnectionTimeout)) => "timedOut",
        Err(ResourceError::OperationNotSupported { .. }) => "unavailable",
        Err(_) => "cannotConnect",
    }
}

pub(super) async fn test_connection(
    State(state): State<ConnectionsState>,
    identity: SessionIdentity,
    Json(body): Json<Value>,
) -> Response {
    if let Err(error) = state
        .sessions
        .authorize_profile_write(&identity.ctx, None)
        .await
    {
        return api_error_response(error);
    }
    let draft: ProfileDraft = match serde_json::from_value(body) {
        Ok(draft) => draft,
        Err(_) => return invalid_argument("Invalid connection test draft."),
    };
    // Only the completed observation is an outcome. Request/admission/cleanup
    // failures remain existing ApiError rejections, and raw provider details
    // never cross HTTP or enter a log.
    match state
        .probe_backend
        .probe_authorized_profile(&identity.ctx, draft)
        .await
    {
        Ok(result) => Json(serde_json::json!({ "outcome": outcome(result) })).into_response(),
        Err(error) => api_error_response(error),
    }
}

#[cfg(test)]
mod tests;
