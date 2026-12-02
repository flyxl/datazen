//! Preview and execute imports against a verified SQLite file and table.
#[path = "live_csv_import/formats.rs"]
mod formats;

use std::{collections::HashSet, io::Read as _, path::Path};

use datazen::connection::application::ConnectionService;
use datazen_driver_api::{ConnectionConfig, Value};
use datazen_driver_sqlite::{CsvImportTarget, ImportExecution, ImportFailure, SqliteDriver};
use datazen_ui_api::{
    detect_import_format,
    native_csv_import::{CsvImportChoice, CsvImportReview, ImportWrite},
    parse_csv_import_bounded, CsvParseOptions, ImportCommitMode, ImportDiagnostic,
    ImportErrorStrategy, ImportFinalStatus, ImportFormat, ImportParseErrorKind, ImportParseResult,
    ImportProgress, ImportProgressStatus, ImportRowFailure, ImportRunResult,
};
use serde_json::Value as Json;
use sha2::{Digest, Sha256};

use super::live_transfer::profile;
use formats::Source;

const SETTINGS_MAX_BYTES: u64 = 256 * 1024;
const TABLE_MAX_BYTES: u64 = 4 * 1024 * 1024;
const PREVIEW_ROWS: usize = 100;

struct Prepared {
    review: CsvImportReview,
    target: CsvImportTarget,
    config: ConnectionConfig,
    parsed: ImportParseResult,
}

pub(super) async fn review(
    service: &ConnectionService,
    choice: CsvImportChoice,
    opened_identity: Option<&str>,
) -> Result<CsvImportReview, String> {
    Ok(prepare(service, choice, opened_identity).await?.review)
}

pub(super) async fn append(
    service: &ConnectionService,
    approved: CsvImportReview,
    write: Option<ImportWrite>,
    opened_identity: Option<&str>,
) -> Result<ImportRunResult, String> {
    let current = prepare(service, approved.choice.clone(), opened_identity).await?;
    if current.review != approved {
        return Err("The source file or target table changed. Preview the import again.".into());
    }
    let table = &approved.choice.table;
    if let Some(write) = write.filter(|_| opened_identity.is_some()) {
        return append_table(current, write).await;
    }
    if opened_identity.is_some() {
        return Err("The reviewed table import is missing its mapping.".into());
    }
    let rows = project(&current.parsed, approved.columns.iter());
    let committed_rows = SqliteDriver::append_reviewed_csv(
        &current.config,
        table,
        &current.target,
        &approved.columns,
        &rows,
    )
    .await?;
    Ok(ImportRunResult {
        status: ImportFinalStatus::Completed,
        committed_rows,
        failed_rows: Vec::new(),
        stopped_by: None,
    })
}

async fn append_table(current: Prepared, write: ImportWrite) -> Result<ImportRunResult, String> {
    let mut sources = HashSet::new();
    let mut targets = HashSet::new();
    if write.pairs.is_empty()
        || current
            .parsed
            .diagnostics
            .iter()
            .any(|item| matches!(item, ImportDiagnostic::DuplicateColumn { .. }))
        || write.pairs.iter().any(|pair| {
            !current.parsed.columns.contains(&pair.source)
                || !current.target.columns.contains(&pair.target)
                || !sources.insert(&pair.source)
                || !targets.insert(&pair.target)
        })
    {
        return Err("The import needs a mapping with one source per target column.".into());
    }
    let rows = project(&current.parsed, write.pairs.iter().map(|pair| &pair.source));
    let columns = write
        .pairs
        .iter()
        .map(|pair| pair.target.clone())
        .collect::<Vec<_>>();
    let outcome = SqliteDriver::import_reviewed_rows(
        &current.config,
        &current.review.choice.table,
        &current.target,
        &columns,
        &rows,
        ImportExecution {
            transaction: write.commit == ImportCommitMode::Transaction,
            skip_errors: write.on_error == ImportErrorStrategy::Skip,
        },
        || write.control.cancelled(),
        |processed_rows, outcome| {
            write.control.report(ImportProgress {
                status: ImportProgressStatus::Running,
                processed_rows,
                committed_rows: outcome.committed,
                failed_rows: outcome.failed.len(),
            })
        },
    )
    .await?;
    let csv = detect_import_format(&current.review.file_name) == Some(ImportFormat::Csv);
    let failure = |item: ImportFailure| ImportRowFailure {
        row_index: item.row,
        source_line: current
            .parsed
            .row_origins
            .get(item.row)
            .filter(|line| **line > 0)
            .and_then(|line| i64::try_from(*line).ok()),
        message: if csv {
            item.message.replace("A source row", "A CSV row")
        } else {
            item.message
        },
    };
    let status = if outcome.cancelled {
        ImportFinalStatus::Cancelled
    } else if outcome.stopped.is_some() {
        ImportFinalStatus::Stopped
    } else {
        ImportFinalStatus::Completed
    };
    Ok(ImportRunResult {
        status,
        committed_rows: outcome.committed,
        stopped_by: outcome.stopped.map(failure),
        failed_rows: outcome.failed.into_iter().map(failure).collect(),
    })
}

fn project<'a>(
    parsed: &ImportParseResult,
    sources: impl Iterator<Item = &'a String> + Clone,
) -> Vec<Vec<Value>> {
    parsed
        .rows
        .iter()
        .map(|row| {
            sources
                .clone()
                .map(|key| match row.get(key) {
                    None | Some(Json::Null) => Value::Null,
                    Some(Json::String(value)) => Value::String(value.clone()),
                    Some(Json::Bool(value)) => Value::Bool(*value),
                    Some(Json::Number(value)) => value.as_i64().map_or_else(
                        || value.as_f64().map_or(Value::Null, Value::Float),
                        Value::Integer,
                    ),
                    Some(value) => Value::Json(value.clone()),
                })
                .collect()
        })
        .collect()
}

async fn prepare(
    service: &ConnectionService,
    choice: CsvImportChoice,
    opened_identity: Option<&str>,
) -> Result<Prepared, String> {
    let config = profile(service, &choice.connection_id).await?;
    if config.read_only {
        return Err("The CSV import target is read-only.".into());
    }
    let path = Path::new(&choice.source_path);
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("Could not identify the import file name.")?
        .to_owned();
    let legacy = opened_identity.is_none();
    let format =
        detect_import_format(&file_name).filter(|format| !legacy || *format == ImportFormat::Csv);
    let format = format.filter(|_| path.is_file()).ok_or(if legacy {
        "Choose an existing UTF-8 CSV file."
    } else {
        "Choose an existing CSV, JSON or XLSX file."
    })?;
    let maximum = if legacy {
        SETTINGS_MAX_BYTES
    } else {
        TABLE_MAX_BYTES
    };
    let file = std::fs::File::open(path).map_err(|_| "Could not open the import file.")?;
    let mut bytes = Vec::new();
    file.take(maximum + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Could not read the import file.")?;
    if bytes.len() as u64 > maximum {
        return Err(if legacy {
            "The CSV must be at most 256 KiB."
        } else {
            "The import file must be at most 4 MiB."
        }
        .into());
    }
    let Source {
        parsed,
        sheets,
        chosen_sheet,
    } = if legacy {
        settings_csv(&bytes, &choice.options)?
    } else if format == ImportFormat::Xlsx {
        formats::xlsx(&bytes, choice.sheet.as_deref())?
    } else {
        let text = formats::decode(&bytes, &choice.encoding)?;
        match format {
            ImportFormat::Csv => formats::csv(&text, &choice.options)?,
            ImportFormat::Json => formats::json(&text)?,
            ImportFormat::Xlsx => return Err("The selected file format is not supported.".into()),
        }
    };
    let target = SqliteDriver::inspect_csv_import_target(&config, &choice.table).await?;
    if opened_identity.is_some_and(|identity| identity != target.identity) {
        return Err("The SQLite file changed. Reopen the connection before importing.".into());
    }
    if legacy
        && parsed
            .columns
            .iter()
            .any(|name| !target.columns.contains(name))
    {
        return Err("Every CSV header must match an existing writable column exactly.".into());
    }
    let facts = serde_json::to_vec(&(
        &target.identity,
        &target.ddl,
        &target.columns,
        &target.column_types,
    ))
    .map_err(|_| "Could not prepare the SQLite target review.")?;
    let preview_rows = parsed
        .rows
        .iter()
        .take(PREVIEW_ROWS)
        .map(|row| {
            parsed
                .columns
                .iter()
                .map(|key| row.get(key).cloned().unwrap_or_default())
                .collect()
        })
        .collect();
    let review = CsvImportReview {
        choice,
        file_name,
        target_name: config.name.clone(),
        columns: parsed.columns.clone(),
        target_columns: target
            .columns
            .iter()
            .cloned()
            .zip(target.column_types.iter().cloned())
            .collect(),
        preview_rows,
        diagnostics: parsed.diagnostics.clone(),
        sheet_names: sheets,
        selected_sheet: chosen_sheet,
        row_count: parsed.rows.len(),
        file_digest: Sha256::digest(&bytes).into(),
        table_digest: Sha256::digest(facts).into(),
    };
    Ok(Prepared {
        review,
        target,
        config,
        parsed,
    })
}

fn settings_csv(bytes: &[u8], options: &CsvParseOptions) -> Result<Source, String> {
    let input = std::str::from_utf8(bytes).map_err(|_| "The CSV must be UTF-8.")?;
    let mut parsed = parse_csv_import_bounded(
        input.trim_start_matches('\u{feff}'),
        &CsvParseOptions {
            first_row_is_header: false,
            ..options.clone()
        },
        101,
        20,
        2020,
    )
    .map_err(|error| match error.kind {
        ImportParseErrorKind::UnterminatedQuote => "The CSV contains an unterminated quoted field.",
        ImportParseErrorKind::TooLarge => {
            "The CSV needs headers and 1–100 data rows with at most 20 columns."
        }
        _ => "Could not parse the CSV file.",
    })?;
    if !parsed.diagnostics.is_empty() {
        return Err("The CSV has rows with the wrong number of fields.".into());
    }
    if parsed.rows.len() < 2 || parsed.columns.is_empty() {
        return Err("The CSV needs headers and 1–100 data rows with at most 20 columns.".into());
    }
    let header = parsed.rows.remove(0);
    parsed.row_origins.remove(0);
    let names = parsed
        .columns
        .iter()
        .map(|key| {
            header
                .get(key)
                .and_then(Json::as_str)
                .filter(|value| !value.trim().is_empty())
                .map(str::to_owned)
        })
        .collect::<Option<Vec<_>>>()
        .ok_or("CSV headers must not be blank.")?;
    if names.iter().collect::<HashSet<_>>().len() != names.len() {
        return Err("The CSV has duplicate headers.".into());
    }
    for record in &mut parsed.rows {
        *record = parsed
            .columns
            .iter()
            .zip(&names)
            .map(|(old, new)| (new.clone(), record.remove(old).unwrap_or_default()))
            .collect();
    }
    parsed.columns = names;
    Ok(Source {
        parsed,
        sheets: Vec::new(),
        chosen_sheet: None,
    })
}
