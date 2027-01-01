//! Native query-error diagnosis request bound to the failed editor target.
use crate::{
    ai_query_actions::redact_sensitive_text, BuiltinLanguage, DiagnosisResult, NativeQueryDatabase,
};

#[derive(Clone, PartialEq, Eq)]
pub struct NativeQueryDiagnosisRequest {
    pub language: BuiltinLanguage,
    pub target: NativeQueryDatabase,
    /// Already redacted by the shared query-action sanitizer.
    pub sql: String,
    /// Already redacted by the shared query-action sanitizer.
    pub error_message: String,
}

impl NativeQueryDiagnosisRequest {
    /// The same required fields as the original query-action context, without
    /// allocating a context or pretending the connection ID is a session ID.
    pub fn can_build(
        target: &NativeQueryDatabase,
        database_type: &str,
        sql: &str,
        error: &str,
    ) -> bool {
        [
            sql,
            error,
            &target.connection_id,
            database_type,
            &target.database,
        ]
        .iter()
        .all(|field| !field.trim().is_empty())
    }

    /// Build the existing host DTO only when the user requests diagnosis.
    /// SQL must retain its exact source until the sanitizer runs; the error
    /// used to be trimmed by the JSON context parser and remains so here.
    pub fn for_failed_query(
        language: BuiltinLanguage,
        target: &NativeQueryDatabase,
        database_type: &str,
        sql: &str,
        error: &str,
    ) -> Option<Self> {
        Self::can_build(target, database_type, sql, error).then(|| Self {
            language,
            target: target.clone(),
            sql: redact_sensitive_text(sql),
            error_message: redact_sensitive_text(error.trim()),
        })
    }
}

pub enum NativeQueryDiagnosisUpdate {
    Finished {
        id: String,
        result: Result<DiagnosisResult, String>,
    },
}

#[cfg(test)]
mod tests;
