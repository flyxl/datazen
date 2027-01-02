use datazen_ui_api::native_legacy_snippets::{
    unique_snippet_ids, Error, Outcome, Request, SnippetMutation, SqlSnippet,
};
use datazen_ui_api::{Snippet, SnippetMetadata};
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Update<'a> {
    organization_id: &'a str,
    principal_id: &'a str,
    mutation: &'a SnippetMutation,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Receipt {
    organization_id: String,
    principal_id: String,
    snippets: Vec<SqlSnippet>,
    changed: bool,
}

pub(super) enum Witness {
    Refresh,
    Upsert(SqlSnippet),
    Delete(String),
}

fn exact_row(snippet: Snippet) -> Result<SqlSnippet, Error> {
    let metadata = snippet.metadata.ok_or(Error::Invalid)?;
    if metadata.id.trim().is_empty() {
        return Err(Error::Invalid);
    }
    Ok(SqlSnippet {
        id: metadata.id,
        prefix: snippet.name,
        description_key: metadata.description,
        template: snippet.sql,
    })
}

pub(super) fn prepare(
    request: Request,
    organization_id: &str,
    principal_id: &str,
    new_id: impl FnOnce() -> Result<String, Error>,
) -> Result<(Option<String>, Witness), Error> {
    if organization_id.is_empty() || principal_id.is_empty() {
        return Err(Error::Unavailable);
    }
    let mutation = match request {
        Request::Refresh => return Ok((None, Witness::Refresh)),
        Request::AddSettings {
            prefix,
            sql,
            description,
        } => SnippetMutation::Add {
            snippet: SqlSnippet {
                id: new_id()?,
                prefix,
                description_key: description,
                template: sql,
            },
        },
        Request::EditSettings {
            expected,
            prefix,
            sql,
            description,
        } => {
            let expected = exact_row(expected)?;
            let replacement = SqlSnippet {
                id: expected.id.clone(),
                prefix,
                template: sql,
                description_key: description,
            };
            SnippetMutation::Replace {
                expected,
                replacement,
            }
        }
        Request::Delete { expected } => SnippetMutation::Delete {
            expected: exact_row(expected)?,
        },
        Request::Add { .. } | Request::Edit { .. } => return Err(Error::Unsupported),
    };
    let body = serde_json::to_string(&Update {
        organization_id,
        principal_id,
        mutation: &mutation,
    })
    .map_err(|_| Error::Invalid)?;
    let witness = match mutation {
        SnippetMutation::Add { snippet }
        | SnippetMutation::Replace {
            replacement: snippet,
            ..
        } => Witness::Upsert(snippet),
        SnippetMutation::Delete { expected } => Witness::Delete(expected.id),
    };
    Ok((Some(body), witness))
}

pub(super) fn decode(
    bytes: &[u8],
    organization_id: &str,
    principal_id: &str,
    witness: Witness,
) -> Result<Outcome, Error> {
    let receipt: Receipt = serde_json::from_slice(bytes).map_err(|_| Error::Unavailable)?;
    if receipt.organization_id != organization_id || receipt.principal_id != principal_id {
        return Err(Error::Stale);
    }
    let ids = unique_snippet_ids(&receipt.snippets).ok_or(Error::Unavailable)?;
    let confirmed = match &witness {
        Witness::Refresh => !receipt.changed,
        Witness::Upsert(expected) => receipt.snippets.contains(expected),
        Witness::Delete(id) => receipt.changed && !ids.contains(id.as_str()),
    };
    if !confirmed {
        return Err(Error::Stale);
    }
    let rows = receipt
        .snippets
        .into_iter()
        .map(|row| Snippet {
            name: row.prefix,
            sql: row.template,
            metadata: Some(SnippetMetadata {
                id: row.id,
                description: row.description_key,
            }),
        })
        .collect();
    Ok(match witness {
        Witness::Refresh => Outcome::Refreshed(rows),
        _ if receipt.changed => Outcome::Applied(rows),
        _ => Outcome::Unchanged(rows),
    })
}

#[cfg(test)]
mod tests;
