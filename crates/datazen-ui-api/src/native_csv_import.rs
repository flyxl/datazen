//! Reviewed table imports shared by the native UI and its host worker.
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

use crate::{CsvParseOptions, ImportDiagnostic, NativeStructureTarget};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportColumnPair {
    pub source: String,
    pub target: String,
}

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ImportCommitMode {
        Transaction => "transaction",
        Autocommit => "autocommit",
    }
}

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ImportErrorStrategy {
        Stop => "stop",
        Skip => "skip",
    }
}

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ImportProgressStatus {
        Running => "running",
        Completed => "completed",
        Stopped => "stopped",
        Cancelled => "cancelled",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportProgress {
    pub status: ImportProgressStatus,
    pub processed_rows: usize,
    pub committed_rows: usize,
    pub failed_rows: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportRowFailure {
    pub row_index: usize,
    pub source_line: Option<i64>,
    pub message: String,
}

wire_enum! {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum ImportFinalStatus {
        Completed => "completed",
        Stopped => "stopped",
        Cancelled => "cancelled",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportRunResult {
    pub status: ImportFinalStatus,
    pub committed_rows: usize,
    pub failed_rows: Vec<ImportRowFailure>,
    pub stopped_by: Option<ImportRowFailure>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CsvImportChoice {
    pub source_path: String,
    pub connection_id: String,
    pub table: String,
    pub options: CsvParseOptions,
    pub bound_table: Option<NativeStructureTarget>,
    pub encoding: String,
    pub sheet: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CsvImportReview {
    pub choice: CsvImportChoice,
    pub file_name: String,
    pub target_name: String,
    pub columns: Vec<String>,
    pub target_columns: Vec<(String, String)>,
    pub preview_rows: Vec<Vec<serde_json::Value>>,
    pub diagnostics: Vec<ImportDiagnostic>,
    pub sheet_names: Vec<String>,
    pub selected_sheet: Option<String>,
    pub row_count: usize,
    pub file_digest: [u8; 32],
    pub table_digest: [u8; 32],
}

#[derive(Clone, Debug, Default)]
pub struct ImportControl(Arc<ImportState>);

#[derive(Debug, Default)]
struct ImportState {
    cancelled: AtomicBool,
    progress: Mutex<Option<ImportProgress>>,
}

impl PartialEq for ImportControl {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl ImportControl {
    pub fn cancel(&self) {
        self.0.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn cancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::Relaxed)
    }

    pub fn report(&self, progress: ImportProgress) {
        if let Ok(mut current) = self.0.progress.lock() {
            *current = Some(progress);
        }
    }

    pub fn progress(&self) -> Option<ImportProgress> {
        self.0.progress.lock().ok()?.clone()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImportWrite {
    pub pairs: Vec<ImportColumnPair>,
    pub commit: ImportCommitMode,
    pub on_error: ImportErrorStrategy,
    pub control: ImportControl,
}

#[cfg(test)]
mod import_contract_tests {
    #[test]
    fn crate_root_surface_is_reexported() {
        let _: Option<crate::ImportRunResult> = None;
        let _: Option<crate::ImportProgress> = None;
        let _: Option<crate::ImportRowFailure> = None;
        let _: Option<crate::ImportCommitMode> = None;
        let _: Option<crate::ImportErrorStrategy> = None;
        let _: Option<crate::ImportColumnPair> = None;
    }
}
