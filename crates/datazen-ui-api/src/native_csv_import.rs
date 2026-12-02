//! Reviewed table imports shared by the native UI and its host worker.
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

use crate::{
    CsvParseOptions, ImportColumnPair, ImportCommitMode, ImportDiagnostic, ImportErrorStrategy,
    ImportProgress, NativeStructureTarget,
};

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
