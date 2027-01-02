use super::*;
use crate::storage::EditorPreferenceWrite;
use axum::extract::rejection::JsonRejection;
use datazen::settings::editor_preferences::{
    EditorPreferenceChange, EditorPreferenceError, EditorPreferenceValues,
};
use datazen::shared::error::{ApiError, ApiErrorCode};
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Receipt<'a> {
    organization_id: &'a str,
    principal_id: &'a str,
    values: EditorPreferenceValues,
    changed: bool,
}

fn receipt(identity: &SessionIdentity, values: EditorPreferenceValues, changed: bool) -> Response {
    Json(Receipt {
        organization_id: identity.ctx.organization_id.as_str(),
        principal_id: identity.ctx.principal_id.as_str(),
        values,
        changed,
    })
    .into_response()
}

fn unavailable() -> Response {
    api_error_response(ApiError::new(
        ApiErrorCode::ServiceUnavailable,
        "Saved editor preferences are unavailable.",
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Update {
    organization_id: String,
    principal_id: String,
    change: EditorPreferenceChange,
}

pub(super) async fn read(
    State(state): State<SettingsState>,
    identity: SessionIdentity,
) -> Response {
    let store = ServerSettingsStore::scoped(identity.ctx.organization_id.as_str(), state.store);
    no_store(match store.read_editor_preferences().await {
        Ok(values) => receipt(&identity, values, false),
        Err(_) => unavailable(),
    })
}

pub(super) async fn write(
    State(state): State<SettingsState>,
    identity: SessionIdentity,
    body: Result<Json<Update>, JsonRejection>,
) -> Response {
    let update = match body {
        Ok(Json(update)) => update,
        Err(error) if error.status() == StatusCode::PAYLOAD_TOO_LARGE => {
            return no_store(api_error_response(ApiError::new(
                ApiErrorCode::PayloadTooLarge,
                "The editor preference is too large.",
            )));
        }
        Err(_) => return no_store(invalid_argument("The editor preference update is invalid.")),
    };
    if update.organization_id != identity.ctx.organization_id.as_str()
        || update.principal_id != identity.ctx.principal_id.as_str()
    {
        return no_store(api_error_response(ApiError::new(
            ApiErrorCode::PermissionDenied,
            "The signed-in identity changed. Reload before changing settings.",
        )));
    }
    let store = ServerSettingsStore::scoped(identity.ctx.organization_id.as_str(), state.store);
    no_store(match store.mutate_editor_preference(update.change).await {
        Ok(EditorPreferenceWrite::Confirmed { values, changed }) => {
            receipt(&identity, values, changed)
        }
        Ok(EditorPreferenceWrite::Rejected(EditorPreferenceError::Changed)) => {
            api_error_response(ApiError::new(
                ApiErrorCode::ContextConflict,
                "The editor preference changed. Refresh before trying again.",
            ))
        }
        Ok(EditorPreferenceWrite::Rejected(EditorPreferenceError::Invalid)) => {
            invalid_argument("The editor preference update is invalid.")
        }
        Err(_) => unavailable(),
    })
}

#[cfg(test)]
mod tests;
