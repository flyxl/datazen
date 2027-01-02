use std::{
    collections::HashSet,
    path::Path,
    sync::{mpsc, Arc, Mutex},
};

use datazen::export::{self, ExportError, TableDataSource, TableExportInput};
use datazen::jobs::CancelToken;
use datazen::table_browsing::api::NativeRowProvenance;
use datazen_driver_api::filters::SortCondition;
use datazen_ui::platform::export_format::{format_rows_as_bytes, ProvidedColumn};
use datazen_ui_api::{
    native_batch_export::{DataFormat, Job, Outcome, Progress},
    native_grid_export::{Request, Scope},
};

use super::{
    live_table_targets::TableTarget,
    table_command_runner::SessionRunner,
    table_export::{core_format, Source},
    table_page_receipt::{Receipt, STALE},
    Cell, Counter, FilterCondition, LiveSession, NativeTableDefaultOrder, RowChangeTableContext,
};

#[path = "grid_export/verified_loaded.rs"]
mod verified_loaded;

pub(super) const UNAVAILABLE: &str = "The table data export worker is unavailable.";

pub(super) struct Work {
    request: Request,
    cancel: CancelToken,
    progress: mpsc::SyncSender<Progress>,
    result: mpsc::Sender<Outcome>,
}

impl Work {
    pub fn new(request: Request) -> (Self, Job) {
        let cancel = CancelToken::new();
        let (progress, progress_rx) = mpsc::sync_channel(8);
        let (result, result_rx) = mpsc::channel();
        let job = Job {
            progress: progress_rx,
            result: result_rx,
            cancel: cancel.flag(),
        };
        (
            Self {
                request,
                cancel,
                progress,
                result,
            },
            job,
        )
    }

    pub fn unavailable(self) {
        let _ = self.result.send(Outcome::Failed(UNAVAILABLE.into()));
    }

    pub async fn run(self, live: &Arc<Mutex<LiveSession>>, latest: Option<&Receipt>) {
        let outcome = match self.write(live, latest).await {
            Ok(()) => Outcome::Saved,
            Err(ExportError::Cancelled) => Outcome::Aborted,
            Err(ExportError::Validation(message)) => Outcome::Failed(message),
            Err(ExportError::Io(error)) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                Outcome::Failed("The destination already exists. Choose a new file.".into())
            }
            Err(ExportError::Io(_)) => {
                Outcome::Failed("Could not write the selected export destination.".into())
            }
            Err(_) => Outcome::Failed("Could not export the selected table data.".into()),
        };
        let _ = self.result.send(outcome);
    }

    async fn write(
        &self,
        live: &Arc<Mutex<LiveSession>>,
        latest: Option<&Receipt>,
    ) -> Result<(), ExportError> {
        self.check_cancel()?;
        let request = &self.request;
        let receipt = latest
            .filter(|read| read.owner == request.page)
            .ok_or_else(|| invalid(STALE))?;
        let (target, driver, handle) = {
            let (session, target) = receipt.current(live).map_err(invalid)?;
            (
                target,
                session.driver.clone().ok_or_else(|| invalid(STALE))?,
                session.handle.clone().ok_or_else(|| invalid(STALE))?,
            )
        };
        let selected = column_indexes(&receipt.headers, &request.columns)?;
        let path = &request.path;
        validate_path(path, request.format)?;
        let key = receipt.primary_keys.first();
        if request.format == DataFormat::SqlUpdate {
            if receipt.primary_keys.is_empty()
                || !receipt
                    .primary_keys
                    .iter()
                    .all(|pk| request.columns.contains(pk))
            {
                return Err(invalid(
                    "Select every primary-key column for SQL UPDATE export.",
                ));
            }
        }
        match &request.scope {
            Scope::Loaded(rows) => {
                let body = if request.format == DataFormat::SqlUpdate {
                    let source = Source::new(driver, handle, self.cancel.clone());
                    verified_loaded::format(
                        &source,
                        receipt,
                        &target,
                        &request.columns,
                        rows,
                        &self.cancel,
                    )
                    .await?
                } else {
                    format_loaded(receipt, rows, &selected, request.format)?
                };
                let (_attachment, _) = receipt.current(live).map_err(invalid)?;
                self.check_cancel()?;
                crate::jobs::save_new_bytes(path, &body).map_err(ExportError::Io)
            }
            Scope::Entire | Scope::Filtered => {
                use datazen::table_browsing::api::{
                    preview_table_read_for_export, TableReadPreviewRequest,
                };
                let source = if matches!(&request.scope, Scope::Filtered) {
                    let runner = SessionRunner {
                        pinned: Some((driver.clone(), handle.clone())),
                        session: live.clone(),
                        inline: None,
                    };
                    let preview = preview_table_read_for_export(
                        driver.as_ref(),
                        TableReadPreviewRequest {
                            manual_handle: None,
                            context: receipt.context.clone(),
                            page: 0,
                            page_size: 1,
                            filters: receipt.filters.clone(),
                            sorts: receipt.sorts.clone(),
                            raw_where: None,
                            filter_logic: None,
                            count_strategy: None,
                            default_order_columns: None,
                            after_key: None,
                            require_keyset: None,
                            cursor_depth: None,
                            unbounded: Some(true),
                        },
                        Counter::new(1),
                        crate::host_request_context().clone(),
                        &runner,
                        receipt.order,
                        &request.columns,
                        request.format == DataFormat::SqlUpdate,
                    )
                    .await
                    .map_err(|_| invalid("Could not prepare the current filtered table export."))?;
                    TableDataSource::Sql {
                        sql: preview.data_sql,
                    }
                } else {
                    TableDataSource::Table
                };
                self.check_cancel()?;
                let table = TableExportInput {
                    table_name: receipt.owner.table.clone(),
                    schema: None,
                    columns: request.columns.clone(),
                    ddl: None,
                    primary_key: key.cloned(),
                    source,
                };
                let staged = Source::new(driver, handle, self.cancel.clone())
                    .stage_table(
                        target,
                        table,
                        core_format(request.format),
                        path,
                        Some(self.progress.clone()),
                        false,
                    )
                    .await?;
                let (_attachment, _) = receipt.current(live).map_err(invalid)?;
                self.check_cancel()?;
                staged
                    .file
                    .persist_noclobber(path)
                    .map_err(|error| ExportError::Io(error.error))?;
                Ok(())
            }
        }
    }

    fn check_cancel(&self) -> Result<(), ExportError> {
        if self.cancel.is_cancelled() {
            Err(ExportError::Cancelled)
        } else {
            Ok(())
        }
    }
}

fn validate_path(path: &Path, format: DataFormat) -> Result<(), ExportError> {
    export::validate_export_path(path)?;
    if !path.is_absolute()
        || !path
            .extension()
            .and_then(|suffix| suffix.to_str())
            .is_some_and(|suffix| suffix.eq_ignore_ascii_case(format.file_extension()))
    {
        return Err(invalid(
            "Choose a new file with the selected format's extension.",
        ));
    }
    Ok(())
}

fn column_indexes(headers: &[String], requested: &[String]) -> Result<Vec<usize>, ExportError> {
    let mut seen = HashSet::new();
    if requested.is_empty() {
        return Err(invalid("Select at least one column."));
    }
    requested
        .iter()
        .map(|name| {
            let mut matches = headers
                .iter()
                .enumerate()
                .filter(|(_, column)| *column == name);
            let (index, _) = matches.next().ok_or_else(|| invalid(STALE))?;
            if matches.next().is_some() || !seen.insert(index) {
                return Err(invalid(STALE));
            }
            Ok(index)
        })
        .collect()
}

fn format_loaded(
    receipt: &Receipt,
    rows: &[usize],
    columns: &[usize],
    format: DataFormat,
) -> Result<Vec<u8>, ExportError> {
    if format == DataFormat::SqlUpdate {
        return Err(invalid(
            "SQL UPDATE requires a verified physical table read.",
        ));
    }
    if rows.is_empty() || rows.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err(invalid("Select at least one loaded row."));
    }
    let find_row = |index| receipt.rows.get(index).ok_or_else(|| invalid(STALE));
    if format == DataFormat::Json && receipt.provenance == NativeRowProvenance::DriverTyped {
        let max_column = columns
            .iter()
            .max()
            .copied()
            .ok_or_else(|| invalid(STALE))?;
        let selected = rows
            .iter()
            .map(|&index| {
                let row = find_row(index)?;
                (row.len() > max_column)
                    .then_some(row.as_slice())
                    .ok_or_else(|| invalid(STALE))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let projection = columns
            .iter()
            .map(|&index| (receipt.headers[index].as_str(), index))
            .collect::<Vec<_>>();
        return export::format_provided_typed_json(&projection, &selected)
            .map_err(|_| invalid("Could not format the loaded table data."));
    }
    let provided = columns
        .iter()
        .map(|&index| ProvidedColumn {
            name: receipt.headers[index].clone(),
        })
        .collect::<Vec<_>>();
    let values = rows
        .iter()
        .map(|&index| {
            let row = find_row(index)?;
            columns
                .iter()
                .map(|&index| {
                    let cell = row.get(index).ok_or_else(|| invalid(STALE))?;
                    serde_json::to_value(cell)
                        .map_err(|_| invalid("Could not format a loaded table value."))
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .collect::<Result<Vec<_>, _>>()?;
    if format == DataFormat::Parquet {
        return Err(invalid("Choose a streaming scope to export Parquet."));
    }
    format_rows_as_bytes(
        &receipt.owner.table,
        &provided,
        &values,
        format,
        Some(receipt.context.driver_type.as_str()),
        receipt.primary_keys.first().map(String::as_str),
    )
    .map_err(|_| invalid("Could not format the loaded table data."))
}

fn invalid(message: &str) -> ExportError {
    ExportError::Validation(message.into())
}

#[cfg(test)]
#[path = "grid_export/tests.rs"]
mod tests;
