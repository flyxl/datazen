//! Native query-error diagnosis request bound to the failed editor target.
use crate::{BuiltinLanguage, DiagnosisResult, NativeQueryDatabase};

pub struct NativeQueryDiagnosisRequest {
    pub language: BuiltinLanguage,
    pub target: NativeQueryDatabase,
    /// Already redacted by the shared query-action context builder.
    pub sql: String,
    /// Already redacted by the shared query-action context builder.
    pub error_message: String,
}

pub enum NativeQueryDiagnosisUpdate {
    Finished {
        id: String,
        result: Result<DiagnosisResult, String>,
    },
}
