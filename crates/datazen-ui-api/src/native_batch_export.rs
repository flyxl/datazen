//! Batch export request, progress and cancellation exposed to Rune.

use std::path::PathBuf;
use std::sync::{atomic::AtomicBool, mpsc::Receiver, Arc};

use crate::native_navigator_objects::Attachment;

/// React's `BatchExportMode` union.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BatchExportMode {
    StructureOnly,
    DataOnly,
    #[default]
    DataAndStructure,
}

impl BatchExportMode {
    /// The i18n key React uses for this mode's radio label.
    pub fn label_key(self) -> &'static str {
        match self {
            Self::StructureOnly => "common.structureOnly",
            Self::DataOnly => "common.dataOnly",
            Self::DataAndStructure => "batchExport.modeDataAndStructure",
        }
    }
}

// The dialog supplies its own mode default. Format and output container
// have the same defaults and persisted values as the job contract.
pub use crate::{BatchExportDataFormat as DataFormat, BatchExportOutputMode as OutputMode};

impl DataFormat {
    pub fn file_extension(self) -> &'static str {
        crate::format_extension(self)
    }

    pub fn value(self) -> &'static str {
        self.as_str()
    }

    /// The visible label behind the option (React's `option.label`).
    pub fn label(self) -> &'static str {
        match self {
            Self::Csv => "CSV",
            Self::Tsv => "TSV",
            Self::Json => "JSON",
            Self::Markdown => "Markdown",
            Self::Xlsx => "Excel (XLSX)",
            Self::Parquet => "Parquet",
            Self::SqlInsert => "SQL INSERT",
            Self::SqlUpdate => "SQL UPDATE",
        }
    }

    pub fn from_value(value: &str) -> Self {
        match value {
            "tsv" => Self::Tsv,
            "json" => Self::Json,
            "markdown" => Self::Markdown,
            "xlsx" => Self::Xlsx,
            "parquet" => Self::Parquet,
            "sql_insert" => Self::SqlInsert,
            "sql_update" => Self::SqlUpdate,
            _ => Self::Csv,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Relation {
    pub schema: String,
    pub name: String,
}

pub struct Spec {
    pub owner: Attachment,
    pub database: String,
    pub tables: Vec<Relation>,
    /// Optional explicit projection for one table's data export.
    pub columns: Option<Vec<String>>,
    pub mode: BatchExportMode,
    pub format: DataFormat,
    pub output: OutputMode,
}

pub struct Destination {
    pub file_name: String,
    pub extension: &'static str,
}

pub struct Request {
    pub spec: Spec,
    pub path: PathBuf,
}

pub struct Progress {
    pub current: usize,
    pub rows_written: u64,
}

pub enum Outcome {
    Saved,
    Aborted,
    Failed(String),
}

pub struct Job {
    pub progress: Receiver<Progress>,
    pub result: Receiver<Outcome>,
    pub cancel: Arc<AtomicBool>,
}
