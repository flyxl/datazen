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

/// React's `BatchExportDataFormat` union, in the order of `DATA_FORMAT_OPTIONS`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DataFormat {
    #[default]
    Csv,
    Tsv,
    Json,
    Markdown,
    Xlsx,
    Parquet,
    SqlInsert,
    SqlUpdate,
}

impl DataFormat {
    pub fn file_extension(self) -> &'static str {
        match self {
            Self::Markdown => "md",
            Self::SqlInsert | Self::SqlUpdate => "sql",
            other => other.value(),
        }
    }

    /// The stored value behind the option (React's `option.value`).
    pub fn value(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Tsv => "tsv",
            Self::Json => "json",
            Self::Markdown => "markdown",
            Self::Xlsx => "xlsx",
            Self::Parquet => "parquet",
            Self::SqlInsert => "sql_insert",
            Self::SqlUpdate => "sql_update",
        }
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

/// React's `BatchExportOutputMode` union.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum OutputMode {
    #[default]
    Single,
    Zip,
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
