//! Built-in language preference HTTP edge. A raw current value supports
//! existing/custom locale strings without normalizing or overwriting them
//! until the user explicitly selects a supported Rune locale.
use super::*;
use datazen::shared::error::{ApiError, ApiErrorCode};
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LanguageReceipt<'a> {
    organization_id: &'a str,
    principal_id: &'a str,
    language: String,
}

fn receipt(identity: &SessionIdentity, language: String) -> Response {
    (
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        Json(LanguageReceipt {
            organization_id: identity.ctx.organization_id.as_str(),
            principal_id: identity.ctx.principal_id.as_str(),
            language,
        }),
    )
        .into_response()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct LanguageUpdate {
    organization_id: String,
    principal_id: String,
    expected: String,
    language: String,
}

pub(super) async fn read(
    State(state): State<SettingsState>,
    identity: SessionIdentity,
) -> Response {
    let store = ServerSettingsStore::scoped(identity.ctx.organization_id.as_str(), state.store);
    match store.read_language().await {
        Ok(language) => receipt(&identity, language),
        Err(error) => settings_error_response(error.into()),
    }
}

pub(super) async fn write(
    State(state): State<SettingsState>,
    identity: SessionIdentity,
    Json(update): Json<LanguageUpdate>,
) -> Response {
    // Assertions only: never use body values to select the organization.
    // The real login-session binding remains the router's CSRF HMAC gate.
    if update.organization_id != identity.ctx.organization_id.as_str()
        || update.principal_id != identity.ctx.principal_id.as_str()
    {
        return api_error_response(ApiError::new(
            ApiErrorCode::PermissionDenied,
            "The signed-in identity changed. Reload before changing settings.",
        ));
    }
    // This UI endpoint admits precisely the two built-in locales. Existing
    // non-builtin persisted values still round-trip unchanged on read/legacy PUT.
    if !matches!(update.language.as_str(), "en" | "zh-CN") {
        return invalid_argument("Choose a supported built-in language.");
    }
    let store = ServerSettingsStore::scoped(identity.ctx.organization_id.as_str(), state.store);
    match store
        .update_language(update.expected, update.language)
        .await
    {
        Ok(Some(language)) => receipt(&identity, language),
        Ok(None) => api_error_response(ApiError::new(
            ApiErrorCode::ContextConflict,
            "The language preference changed. Refresh before trying again.",
        )),
        Err(error) => settings_error_response(error.into()),
    }
}

#[cfg(test)]
mod tests;
