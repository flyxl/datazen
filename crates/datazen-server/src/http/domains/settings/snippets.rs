//! Mounted editor snippet reads and exact row mutations. The existing
//! cookie/CSRF session remains the authority; body IDs are assertions only.
use super::*;
use crate::storage::SnippetWrite;
use axum::extract::rejection::JsonRejection;
use axum::http::{header::CACHE_CONTROL, HeaderValue};
use datazen::settings::{
    snippets::{SnippetMutation, SnippetMutationError},
    SqlSnippet,
};
use datazen::shared::error::{ApiError, ApiErrorCode};
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Receipt<'a> {
    organization_id: &'a str,
    principal_id: &'a str,
    snippets: Vec<SqlSnippet>,
    changed: bool,
}

fn no_store(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn unavailable() -> Response {
    api_error_response(ApiError::new(
        ApiErrorCode::ServiceUnavailable,
        "The saved SQL snippets are unavailable.",
    ))
}

fn receipt(identity: &SessionIdentity, snippets: Vec<SqlSnippet>, changed: bool) -> Response {
    Json(Receipt {
        organization_id: identity.ctx.organization_id.as_str(),
        principal_id: identity.ctx.principal_id.as_str(),
        snippets,
        changed,
    })
    .into_response()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Update {
    organization_id: String,
    principal_id: String,
    mutation: SnippetMutation,
}

pub(super) async fn read(
    State(state): State<SettingsState>,
    identity: SessionIdentity,
) -> Response {
    let store = ServerSettingsStore::scoped(identity.ctx.organization_id.as_str(), state.store);
    no_store(match store.read_sql_snippets().await {
        Ok(rows) => receipt(&identity, rows, false),
        Err(_) => unavailable(),
    })
}

pub(super) async fn write(
    State(state): State<SettingsState>,
    identity: SessionIdentity,
    body: Result<Json<Update>, JsonRejection>,
) -> Response {
    let update_error = |code, message| no_store(api_error_response(ApiError::new(code, message)));
    let update = match body {
        Ok(Json(update)) => update,
        Err(error) if error.status() == StatusCode::PAYLOAD_TOO_LARGE => {
            return update_error(
                ApiErrorCode::PayloadTooLarge,
                "The SQL snippet request is too large.",
            );
        }
        Err(_) => return no_store(invalid_argument("The SQL snippet update is invalid.")),
    };
    if update.organization_id != identity.ctx.organization_id.as_str()
        || update.principal_id != identity.ctx.principal_id.as_str()
    {
        return update_error(
            ApiErrorCode::PermissionDenied,
            "The signed-in identity changed. Reload before changing settings.",
        );
    }
    let store = ServerSettingsStore::scoped(identity.ctx.organization_id.as_str(), state.store);
    no_store(match store.mutate_sql_snippets(update.mutation).await {
        Ok(SnippetWrite::Applied(rows)) => receipt(&identity, rows, true),
        Ok(SnippetWrite::Unchanged(rows)) => receipt(&identity, rows, false),
        Ok(SnippetWrite::Rejected(SnippetMutationError::Changed)) => {
            api_error_response(ApiError::new(
                ApiErrorCode::ContextConflict,
                "The saved SQL snippet changed. Refresh before trying again.",
            ))
        }
        Ok(SnippetWrite::Rejected(SnippetMutationError::Invalid)) => {
            invalid_argument("The SQL snippet update is invalid.")
        }
        Ok(SnippetWrite::Rejected(SnippetMutationError::TooLarge)) => {
            api_error_response(ApiError::new(
                ApiErrorCode::PayloadTooLarge,
                "The saved SQL snippets exceed the size limit.",
            ))
        }
        Ok(SnippetWrite::Rejected(SnippetMutationError::InvalidInventory)) => unavailable(),
        Err(_) => unavailable(),
    })
}

#[cfg(test)]
mod tests;
