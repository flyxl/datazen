use crate::{
    query_error_redaction::redact_sensitive_text, BuiltinLanguage, DiagnosisResult,
    NativeQueryDatabase,
};

#[derive(Clone, PartialEq, Eq)]
pub struct NativeQueryDiagnosisRequest {
    pub language: BuiltinLanguage,
    pub target: NativeQueryDatabase,
    pub sql: String,
    pub error_message: String,
}

impl NativeQueryDiagnosisRequest {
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
