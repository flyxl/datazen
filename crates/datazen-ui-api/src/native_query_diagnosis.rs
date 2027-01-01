//! Native query-error diagnosis request bound to the failed editor target.
use crate::{
    query_error_redaction::redact_sensitive_text, BuiltinLanguage, DiagnosisResult,
    NativeQueryDatabase,
};

#[derive(Clone, PartialEq, Eq)]
pub struct NativeQueryDiagnosisRequest {
    pub language: BuiltinLanguage,
    pub target: NativeQueryDatabase,
    /// Already redacted for the outgoing request.
    pub sql: String,
    /// Already redacted for the outgoing request.
    pub error_message: String,
}

impl NativeQueryDiagnosisRequest {
    /// Require the actual failed query and its connection/database owner;
    /// do not allocate a context or invent a session ID.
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
    /// Keep the exact SQL input until the egress redactor runs; trim the
    /// error message before redaction.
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
