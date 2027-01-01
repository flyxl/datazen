//! The three action descriptors — React `buildExplainAction`,
//! `buildFixSqlAction` and `buildRetryAction` — plus their guards.
//!
//! React stores its callbacks as closure fields on the descriptor. Rust keeps
//! the descriptor a plain data struct and exposes the same call edges as
//! methods with the same signatures and return types:
//!
//! - `ExplainActionDescriptor::invoke(on_explain) -> bool`
//! - `FixSqlActionDescriptor::apply_to_editor(on_apply) -> Option<SqlEditorDraft>`
//! - `RetryActionDescriptor::validate(current) -> RetryValidation`
//! - `RetryActionDescriptor::invoke(current, on_retry) -> RetryValidation`
//!
//! This preserves the "no IPC / no SQL execution in this module" boundary:
//! the caller owns every callback. Building a descriptor never applies SQL,
//! never executes SQL and never clones anything mutable behind the caller's
//! back.

use serde_json::Value;

use super::context::{non_empty_string, resolve_context};
use super::sanitize::canonicalize;
use super::types::{
    BoundParamValue, BoundParams, ExplainActionDescriptor, FixSqlActionDescriptor,
    QueryActionError, QueryActionErrorCode, QueryDiagnosisContextLike, QueryDiagnosisParams,
    RetryActionDescriptor, RetryRequest, RetryValidation, RetryValidationFailure,
    RetryValidationInput, RetryValidationSuccess, SqlDiff, SqlEditorDraft,
};

/// React `buildExplainAction`: reuse the existing diagnosis command input.
pub fn build_explain_action(value: &QueryDiagnosisContextLike) -> ExplainActionDescriptor {
    let (context, error) = resolve_context(value);
    ExplainActionDescriptor {
        enabled: context.is_some(),
        diagnosis_params: context.as_ref().map(|c| c.diagnosis_params.clone()),
        context_fingerprint: context.as_ref().map(|c| c.context_fingerprint.clone()),
        error,
    }
}

impl ExplainActionDescriptor {
    /// React's `invoke(onExplain)`: call the caller-owned diagnosis adapter
    /// only when a context is present; return whether it was called.
    pub fn invoke<F>(&self, on_explain: F) -> bool
    where
        F: FnOnce(QueryDiagnosisParams),
    {
        match &self.diagnosis_params {
            Some(params) => {
                on_explain(params.clone());
                true
            }
            None => false,
        }
    }
}

/// React `String.split(/\r?\n/)`: split on LF, dropping the CR of a CRLF.
fn split_sql_lines(sql: &str) -> Vec<String> {
    sql.split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line).to_owned())
        .collect()
}

/// React `buildSqlDiff`: longest common prefix/suffix of the two line lists,
/// then `- removed` / `+ added` lines. No SQL text is rewritten.
fn build_sql_diff(original_sql: &str, suggested_sql: &str) -> SqlDiff {
    if original_sql == suggested_sql {
        return SqlDiff {
            changed: false,
            removed_lines: Vec::new(),
            added_lines: Vec::new(),
            diff_text: String::new(),
        };
    }
    let original = split_sql_lines(original_sql);
    let suggested = split_sql_lines(suggested_sql);
    let mut prefix = 0usize;
    while prefix < original.len()
        && prefix < suggested.len()
        && original[prefix] == suggested[prefix]
    {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while suffix < original.len() - prefix
        && suffix < suggested.len() - prefix
        && original[original.len() - suffix - 1] == suggested[suggested.len() - suffix - 1]
    {
        suffix += 1;
    }
    let removed_lines = original[prefix..original.len() - suffix].to_vec();
    let added_lines = suggested[prefix..suggested.len() - suffix].to_vec();
    let mut pieces: Vec<String> = Vec::with_capacity(removed_lines.len() + added_lines.len());
    pieces.extend(removed_lines.iter().map(|line| format!("- {line}")));
    pieces.extend(added_lines.iter().map(|line| format!("+ {line}")));
    SqlDiff {
        changed: true,
        removed_lines,
        added_lines,
        diff_text: pieces.join("\n"),
    }
}

/// React `suggestedSql` acceptance: a string is used verbatim (including
/// whitespace — the emptiness check happens in the caller), an object uses
/// its trimmed `suggestedSql` alias, everything else is `null`.
fn suggestion_from(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(text)) => Some(text.clone()),
        Some(Value::Object(record)) => non_empty_string(record.get("suggestedSql")),
        _ => None,
    }
}

/// React `buildFixSqlAction`: build a draft without writing to the editor.
pub fn build_fix_sql_action(
    value: &QueryDiagnosisContextLike,
    suggested_sql: Option<&Value>,
) -> FixSqlActionDescriptor {
    let (context, error) = resolve_context(value);
    let suggestion = suggestion_from(suggested_sql);
    let has_suggestion = suggestion
        .as_ref()
        .is_some_and(|text| !text.trim().is_empty());
    let error = error.or_else(|| {
        if has_suggestion {
            None
        } else {
            Some(QueryActionError::new(
                QueryActionErrorCode::MissingSuggestedSql,
                "No suggested SQL was returned.",
            ))
        }
    });
    let draft = match (context.as_ref(), suggestion, has_suggestion) {
        (Some(context), Some(suggestion), true) => Some(SqlEditorDraft {
            original_sql: context.sql.clone(),
            sql: suggestion.clone(),
            draft_sql: suggestion.clone(),
            diff: build_sql_diff(&context.sql, &suggestion),
        }),
        _ => None,
    };

    FixSqlActionDescriptor {
        enabled: draft.is_some(),
        draft,
        context_fingerprint: context.as_ref().map(|c| c.context_fingerprint.clone()),
        error,
    }
}

impl FixSqlActionDescriptor {
    /// React's `applyToEditor(onApply)`: hand a deep copy of the draft to the
    /// caller and return that same copy. Never applies SQL itself.
    pub fn apply_to_editor<F>(&self, on_apply: F) -> Option<SqlEditorDraft>
    where
        F: FnOnce(SqlEditorDraft),
    {
        let draft = self.draft.clone()?;
        let copy = SqlEditorDraft {
            original_sql: draft.original_sql,
            sql: draft.sql,
            draft_sql: draft.draft_sql,
            diff: SqlDiff {
                changed: draft.diff.changed,
                removed_lines: draft.diff.removed_lines.clone(),
                added_lines: draft.diff.added_lines.clone(),
                diff_text: draft.diff.diff_text,
            },
        };
        on_apply(copy.clone());
        Some(copy)
    }
}

/// Build typed retry parameters from raw JSON, dropping non-whitelisted
/// values (objects and arrays) just as the React `BoundParams` contract does.
pub fn bound_params_from_json(value: Option<&Value>) -> BoundParams {
    let mut params = BoundParams::new();
    if let Some(Value::Object(object)) = value {
        for (key, child) in object {
            if let Some(param) = BoundParamValue::from_json(child) {
                params.insert(key.clone(), param);
            }
        }
    }
    params
}

/// React `equalBoundParams`: compare the canonical (key-sorted) form.
pub fn equal_bound_params(left: &BoundParams, right: &BoundParams) -> bool {
    fn canonical(params: &BoundParams) -> String {
        let object: serde_json::Map<String, Value> = params
            .iter()
            .map(|(key, value)| (key.clone(), value.to_json()))
            .collect();
        canonicalize(&Value::Object(object))
    }
    canonical(left) == canonical(right)
}

/// React `buildRetryAction`: no database command is called by this module.
pub fn build_retry_action(
    value: &QueryDiagnosisContextLike,
    bound_params: Option<&BoundParams>,
) -> RetryActionDescriptor {
    let (context, error) = resolve_context(value);
    let safe_bound_params = bound_params.cloned().unwrap_or_default();
    let request = context.map(|context| RetryRequest {
        sql: context.sql.clone(),
        bound_params: safe_bound_params.clone(),
        context_fingerprint: context.context_fingerprint.clone(),
    });

    RetryActionDescriptor {
        enabled: request.is_some(),
        request: request.clone(),
        input: request,
        error,
    }
}

impl RetryActionDescriptor {
    /// React `validate(current)`: the context/session/sql/params guards, in
    /// that order. A missing request falls back to the resolution error.
    pub fn validate(&self, current: &RetryValidationInput) -> RetryValidation {
        let request = match &self.request {
            Some(request) => request,
            None => {
                return RetryValidation::Failure(RetryValidationFailure {
                    error: self.error.clone().unwrap_or_else(|| {
                        QueryActionError::new(
                            QueryActionErrorCode::EmptyContext,
                            "Query action context is empty.",
                        )
                    }),
                });
            }
        };
        if current.context_fingerprint.as_deref() != Some(request.context_fingerprint.as_str()) {
            return RetryValidation::Failure(RetryValidationFailure {
                error: QueryActionError::new(
                    QueryActionErrorCode::ContextChanged,
                    "Database or schema context changed; review the query before retrying.",
                ),
            });
        }
        if current.sql != request.sql {
            return RetryValidation::Failure(RetryValidationFailure {
                error: QueryActionError::new(
                    QueryActionErrorCode::SqlChanged,
                    "SQL changed; retry uses the current SQL only.",
                ),
            });
        }
        let current_params = current
            .bound_params
            .clone()
            .or_else(|| current.params.clone())
            .unwrap_or_default();
        if !equal_bound_params(&current_params, &request.bound_params) {
            return RetryValidation::Failure(RetryValidationFailure {
                error: QueryActionError::new(
                    QueryActionErrorCode::ParamsChanged,
                    "Bound parameters changed; retry was cancelled.",
                ),
            });
        }
        RetryValidation::Success(RetryValidationSuccess {
            request: RetryRequest {
                sql: request.sql.clone(),
                bound_params: request.bound_params.clone(),
                context_fingerprint: request.context_fingerprint.clone(),
            },
        })
    }

    /// React `invoke(current, onRetry)`: validate first, then call the
    /// caller-owned retry adapter with a copy; never call a DB command.
    pub fn invoke<F>(&self, current: &RetryValidationInput, on_retry: F) -> RetryValidation
    where
        F: FnOnce(RetryRequest),
    {
        let result = self.validate(current);
        if let RetryValidation::Success(success) = &result {
            on_retry(success.request.clone());
        }
        result
    }
}

#[cfg(test)]
mod tests;
