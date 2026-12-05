//! Table-grid data exports own one accepted typed read and its qualified relation.
use std::{
    collections::HashSet,
    path::Path,
    sync::{mpsc, Arc, Mutex},
};

use base64::Engine as _;
use datazen::export::{
    self, ExportError, ExportEvents, ExportProgressEvent, ExportTablesRequest, TableDataSource,
    TableExportInput,
};
use datazen::jobs::CancelToken;
use datazen_ui::platform::{
    export_format::{format_rows_as_text, format_rows_as_xlsx},
    export_plan::{ExportDataFormat, ProvidedColumn},
};
use datazen_ui_api::{
    native_batch_export::{DataFormat, Job, Outcome, Progress},
    native_grid_export::{Page, Request, Scope},
};

use super::{
    bound_structure, navigator_batch_export::Source, Cell, Counter, FilterCondition, LiveSession,
    NativeTableDefaultOrder, QueuedSqlAdmission, RowChangeTableContext, SessionRunner,
    SortCondition,
};

const STALE: &str = "The displayed table page is no longer available.";
pub(super) const UNAVAILABLE: &str = "The table data export worker is unavailable.";

pub(super) struct Receipt {
    pub owner: Page,
    pub admission: QueuedSqlAdmission,
    pub context: RowChangeTableContext,
    pub filters: Option<Vec<FilterCondition>>,
    pub sorts: Option<Vec<SortCondition>>,
    pub order: NativeTableDefaultOrder,
    pub headers: Vec<String>,
    pub primary_key: Option<String>,
    pub rows: Vec<Vec<Option<Cell>>>,
}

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
            let guard = live.lock().map_err(|_| invalid(UNAVAILABLE))?;
            let target = match &receipt.owner.bound {
                Some(bound) => {
                    bound_structure::resolve(bound, &guard).ok_or_else(|| invalid(STALE))?
                }
                None => guard
                    .table_targets
                    .resolve(&receipt.owner.table)
                    .map_err(|_| invalid(STALE))?,
            };
            if guard.connection.as_deref() != Some(receipt.owner.connection.as_str())
                || guard.generation != receipt.owner.session
                || receipt.context.database.as_deref() != Some(target.database.as_str())
                || receipt.context.schema != target.schema
            {
                return Err(invalid(STALE));
            }
            (
                target,
                guard.driver.clone().ok_or_else(|| invalid(STALE))?,
                guard.handle.clone().ok_or_else(|| invalid(STALE))?,
            )
        };
        if !receipt.admission.allows(live) {
            return Err(invalid(STALE));
        }
        let selected = column_indexes(&receipt.headers, &request.columns)?;
        let path = &request.path;
        validate_path(path, request.format)?;
        let key = receipt.primary_key.as_ref();
        if request.format == DataFormat::SqlUpdate
            && key.is_none_or(|pk| !request.columns.contains(pk))
        {
            return Err(invalid(
                "Select the primary-key column for SQL UPDATE export.",
            ));
        }
        match &request.scope {
            Scope::Loaded(rows) => {
                let body = format_loaded(receipt, rows, &selected, request.format)?;
                self.check_cancel()?;
                crate::jobs::save_new_bytes(path, &body).map_err(ExportError::Io)
            }
            Scope::Entire | Scope::Filtered => {
                use datazen::table_browsing::api::{
                    preview_table_read_with_projection, TableReadPreviewRequest,
                };
                let source = if matches!(&request.scope, Scope::Filtered) {
                    let runner = SessionRunner {
                        pinned: Some((driver.clone(), handle.clone())),
                        session: live.clone(),
                        verified_sqlite_nulls: false,
                    };
                    let preview = preview_table_read_with_projection(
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
                        Some(&request.columns),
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
                let plan = ExportTablesRequest {
                    db_session_id: receipt.owner.session.to_string(),
                    cancel_token: None,
                    database_type: Some(driver.driver_type().to_string()),
                    database: Some(target.database),
                    schema: None,
                    mode: export::ExportMode::DataOnly,
                    output_mode: export::OutputMode::Single,
                    data_format: stream_format(request.format),
                    tables: vec![TableExportInput {
                        table_name: receipt.owner.table.clone(),
                        schema: target.schema,
                        columns: request.columns.clone(),
                        ddl: None,
                        primary_key: key.cloned(),
                        source,
                    }],
                };
                let (plans, zipped) = export::prepare_export(&plan)?;
                if zipped {
                    return Err(invalid("The display export needs one output file."));
                }
                let parent = path
                    .parent()
                    .ok_or_else(|| invalid("The export destination is unavailable."))?;
                let temporary = tempfile::NamedTempFile::new_in(parent)?;
                let source = Source::new(driver, handle, self.cancel.clone());
                export::run_single_export(
                    &Events(self.progress.clone()),
                    &source,
                    &plan,
                    &plans,
                    temporary.path(),
                    &self.cancel,
                )
                .await?;
                self.check_cancel()?;
                if !receipt.admission.allows(live) {
                    return Err(invalid(STALE));
                }
                temporary.as_file().sync_all()?;
                temporary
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
    if rows.is_empty() || rows.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err(invalid("Select at least one loaded row."));
    }
    let provided = columns
        .iter()
        .map(|&index| ProvidedColumn {
            name: receipt.headers[index].clone(),
        })
        .collect::<Vec<_>>();
    let values = rows
        .iter()
        .map(|&row| {
            let row = receipt.rows.get(row).ok_or_else(|| invalid(STALE))?;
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
    let formatting = |_| invalid("Could not format the loaded table data.");
    let format = match format {
        DataFormat::Xlsx => {
            let report = format_rows_as_xlsx(&provided, &values).map_err(formatting)?;
            return base64::engine::general_purpose::STANDARD
                .decode(report.data_base64)
                .map_err(|_| invalid("Could not encode the loaded table data."));
        }
        DataFormat::Csv => ExportDataFormat::Csv,
        DataFormat::Tsv => ExportDataFormat::Tsv,
        DataFormat::Json => ExportDataFormat::Json,
        DataFormat::Markdown => ExportDataFormat::Markdown,
        DataFormat::SqlInsert => ExportDataFormat::SqlInsert,
        DataFormat::SqlUpdate => ExportDataFormat::SqlUpdate,
        DataFormat::Parquet => return Err(invalid("Choose a streaming scope to export Parquet.")),
    };
    format_rows_as_text(
        &receipt.owner.table,
        &provided,
        &values,
        format,
        Some(receipt.context.driver_type.as_str()),
        receipt.primary_key.as_deref(),
    )
    .map(|report| report.content.into_bytes())
    .map_err(formatting)
}

fn invalid(message: &str) -> ExportError {
    ExportError::Validation(message.into())
}

fn stream_format(format: DataFormat) -> export::DataFormat {
    match format {
        DataFormat::Csv => export::DataFormat::Csv,
        DataFormat::Tsv => export::DataFormat::Tsv,
        DataFormat::Json => export::DataFormat::Json,
        DataFormat::Markdown => export::DataFormat::Markdown,
        DataFormat::Xlsx => export::DataFormat::Xlsx,
        DataFormat::Parquet => export::DataFormat::Parquet,
        DataFormat::SqlInsert => export::DataFormat::SqlInsert,
        DataFormat::SqlUpdate => export::DataFormat::SqlUpdate,
    }
}

struct Events(mpsc::SyncSender<Progress>);

impl ExportEvents for Events {
    fn progress_callback(&self) -> Arc<dyn Fn(ExportProgressEvent) + Send + Sync> {
        let progress = self.0.clone();
        Arc::new(move |event| {
            let _ = progress.try_send(Progress {
                current: 1,
                rows_written: event.rows_written,
            });
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_projects_unique_columns_in_picked_display_order() {
        let headers = ["a".into(), "b".into(), "c".into()];
        assert_eq!(
            column_indexes(&headers, &["c".into(), "a".into()]).unwrap(),
            [2, 0]
        );
        assert!(column_indexes(&headers, &["a".into(), "a".into()]).is_err());
        assert!(column_indexes(&headers, &["missing".into()]).is_err());
        assert!(column_indexes(&["a".into(), "a".into()], &["a".into()]).is_err());
    }

    #[test]
    fn sqlite_grid_export_preserves_scope_projection_and_destination() {
        use datazen_ui_api::{
            AdapterDelivery, AdapterJob, ColumnFilter, ColumnSort, DesktopAdapter,
        };
        use std::time::Duration;

        let root = tempfile::tempdir().expect("isolated export fixture");
        let mut adapter = super::super::tests::opened_sqlite_adapter(root.path(), "grid.db", true);
        assert!(adapter.begin_job(AdapterJob::ReadTable {
            generation: 2,
            table: "users".into(),
            page: 0,
            page_size: 2,
            sort: Some(ColumnSort {
                column: "id".into(),
                descending: true
            }),
            filter: Some(ColumnFilter {
                column: "name".into(),
                contains: "user-0".into()
            }),
            structured: Vec::new(),
        }));
        let page = (0..300)
            .find_map(|_| {
                let page = adapter
                    .poll_jobs()
                    .into_iter()
                    .find_map(|delivery| match delivery {
                        AdapterDelivery::NativeTablePage { page, .. } => Some(page),
                        _ => None,
                    });
                if page.is_none() {
                    std::thread::sleep(Duration::from_millis(10));
                }
                page
            })
            .expect("table read delivered")
            .expect("read-only table opened");
        assert_eq!(page.page.rows.len(), 2);
        assert_eq!(page.page.rows[1][1], "user-08");

        let owner = Page {
            connection: "live".into(),
            session: 1,
            generation: 2,
            table: "users".into(),
            bound: None,
        };
        let request = |scope, name: &str, generation| Request {
            page: Page {
                generation,
                ..owner.clone()
            },
            scope,
            columns: vec!["name".into()],
            format: DataFormat::Csv,
            path: root.path().join(name),
        };
        let run = |adapter: &mut super::super::LiveAdapter, request| {
            let job = adapter
                .begin_native_grid_export(request)
                .expect("export queued");
            job.result
                .recv_timeout(Duration::from_secs(5))
                .expect("export settled")
        };
        assert!(matches!(
            run(
                &mut adapter,
                request(Scope::Loaded(vec![1]), "selected.csv", 2)
            ),
            Outcome::Saved
        ));
        assert_eq!(
            std::fs::read_to_string(root.path().join("selected.csv"))
                .unwrap()
                .lines()
                .collect::<Vec<_>>(),
            ["name", "user-08"]
        );
        assert!(matches!(
            run(&mut adapter, request(Scope::Filtered, "filtered.csv", 2)),
            Outcome::Saved
        ));
        let actual = std::fs::read_to_string(root.path().join("filtered.csv")).unwrap();
        let expected = std::iter::once("name".to_owned())
            .chain((0..10).rev().map(|index| format!("user-{index:02}")))
            .collect::<Vec<_>>();
        assert_eq!(actual.lines().collect::<Vec<_>>(), expected);
        assert!(matches!(
            run(&mut adapter, request(Scope::Entire, "entire.csv", 2)),
            Outcome::Saved
        ));
        assert_eq!(
            std::fs::read_to_string(root.path().join("entire.csv"))
                .unwrap()
                .lines()
                .count(),
            61
        );
        assert!(matches!(
            run(&mut adapter, request(Scope::Entire, "filtered.csv", 2)),
            Outcome::Failed(_)
        ));
        assert_eq!(
            std::fs::read_to_string(root.path().join("filtered.csv")).unwrap(),
            actual
        );
        assert!(matches!(
            run(&mut adapter, request(Scope::Entire, "stale.csv", 1)),
            Outcome::Failed(_)
        ));
        assert!(!root.path().join("stale.csv").exists());

        let (work, job) = Work::new(request(Scope::Entire, "cancelled.csv", 2));
        job.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(adapter
            .jobs
            .get_mut()
            .unwrap()
            .send(super::super::HostJob::GridExport {
                work,
                #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                owner,
            })
            .is_ok());
        assert!(matches!(
            job.result.recv_timeout(Duration::from_secs(5)).unwrap(),
            Outcome::Aborted
        ));
        assert!(!root.path().join("cancelled.csv").exists());
    }
}
