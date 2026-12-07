use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use datazen::export::{
    self, ExportError, ExportEvents, ExportProgressEvent, ExportSource, ExportTablesRequest,
    TableExportInput,
};
use datazen::jobs::CancelToken;
use datazen_driver_api::{ConnectionHandle, DatabaseDriver, QueryStreamCallback, SqlTarget};
use datazen_ui_api::native_batch_export::{
    BatchExportMode, DataFormat, Destination, Job, Outcome, OutputMode, Progress, Request, Spec,
};

use super::{live_table_targets::ExportRelation, navigator_objects, LiveSession};

pub(super) const UNAVAILABLE: &str = "The table export worker is unavailable.";
const STALE: &str = "The connection changed before the export could run.";

pub(super) struct Work {
    request: Request,
    cancel: CancelToken,
    progress: SyncSender<Progress>,
    reply: Sender<Outcome>,
}

impl Work {
    pub(super) fn new(request: Request) -> (Self, Job) {
        let cancel = CancelToken::new();
        let (progress, progress_rx) = mpsc::sync_channel(16);
        let (reply, result) = mpsc::channel();
        let job = Job {
            progress: progress_rx,
            result,
            cancel: cancel.flag(),
        };
        (
            Self {
                request,
                cancel,
                progress,
                reply,
            },
            job,
        )
    }

    pub(super) fn unavailable(self) {
        let _ = self.reply.send(Outcome::Failed(UNAVAILABLE.into()));
    }

    pub(super) async fn run(self, live: &Mutex<LiveSession>) {
        let result = self.write(live).await;
        let outcome = match result {
            Ok(()) => Outcome::Saved,
            Err(ExportError::Cancelled) => Outcome::Aborted,
            Err(ExportError::Validation(error)) => Outcome::Failed(error),
            Err(ExportError::Io(error)) if error.kind() == std::io::ErrorKind::PermissionDenied => {
                Outcome::Failed("Permission was denied for the selected export destination.".into())
            }
            Err(ExportError::Io(_)) => {
                Outcome::Failed("Could not write the selected export destination.".into())
            }
            Err(_) => Outcome::Failed("The selected tables could not be exported.".into()),
        };
        let _ = self.reply.send(outcome);
    }

    async fn write(&self, live: &Mutex<LiveSession>) -> Result<(), ExportError> {
        self.check_cancel()?;
        let spec = &self.request.spec;
        let (source, relations) = {
            let session = live.lock().map_err(|_| invalid(UNAVAILABLE))?;
            let relations = resolve(&session, spec).ok_or_else(|| invalid(STALE))?;
            let driver = session.driver.clone().ok_or_else(|| invalid(STALE))?;
            let handle = session.handle.clone().ok_or_else(|| invalid(STALE))?;
            (
                Source {
                    driver,
                    handle,
                    cancel: self.cancel.clone(),
                    current: Arc::new(AtomicUsize::new(0)),
                },
                relations,
            )
        };
        let mut export_request = shared_request(spec, &relations);
        let expected_extension = export::default_export_extension(
            &export_request,
            export::export_uses_zip(&export_request),
        );
        let path = self.request.path.as_path();
        export::validate_export_path(path)?;
        if !path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case(expected_extension))
        {
            return Err(invalid(
                "The selected file extension does not match the export format.",
            ));
        }

        for (index, (table, relation)) in
            export_request.tables.iter_mut().zip(&relations).enumerate()
        {
            self.check_cancel()?;
            if export_request.mode != export::ExportMode::DataOnly {
                let ddl = source
                    .driver
                    .execute_command(
                        &source.handle,
                        "get_object_ddl",
                        serde_json::json!({
                            "kind": if relation.is_view { "view" } else { "table" },
                            "database": spec.database,
                            "schema": relation.physical_schema,
                            "name": table.table_name,
                        }),
                    )
                    .await
                    .map_err(|_| invalid("Could not read a selected object's definition."))?;
                let mut ddl = ddl
                    .data
                    .get("ddl")
                    .and_then(serde_json::Value::as_str)
                    .filter(|ddl| !ddl.trim().is_empty())
                    .ok_or_else(|| invalid("A selected object has no definition."))?
                    .trim_end()
                    .to_owned();
                if !ddl.ends_with(';') {
                    ddl.push(';');
                }
                table.ddl = Some(ddl);
            }
            if export_request.mode != export::ExportMode::StructureOnly
                && export_request.data_format == export::DataFormat::SqlUpdate
            {
                let metadata = source
                    .driver
                    .get_table_schema(
                        &source.handle,
                        &table.table_name,
                        &spec.database,
                        relation.physical_schema.as_deref(),
                    )
                    .await
                    .map_err(|_| invalid("Could not read a selected table's primary key."))?;
                table.primary_key = metadata.primary_keys.first().cloned();
            }
            if export_request.mode == export::ExportMode::StructureOnly {
                let _ = self.progress.try_send(Progress {
                    current: index + 1,
                    rows_written: 0,
                });
            }
        }

        let (plans, zipped) = export::prepare_export(&export_request)?;
        let parent = path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .ok_or_else(|| invalid("The export destination is unavailable."))?;
        let staging = tempfile::tempdir_in(parent)?;
        let temporary = staging.path().join("table-export");
        let events = Events {
            progress: self.progress.clone(),
            current: source.current.clone(),
        };
        if zipped {
            export::run_zip_export(
                &events,
                &source,
                &export_request,
                &plans,
                &temporary,
                &self.cancel,
            )
            .await?;
        } else {
            export::run_single_export(
                &events,
                &source,
                &export_request,
                &plans,
                &temporary,
                &self.cancel,
            )
            .await?;
        }
        self.check_cancel()?;
        let session = live.lock().map_err(|_| invalid(UNAVAILABLE))?;
        if navigator_objects::attachment(&session).as_ref() != Some(&spec.owner) {
            return Err(invalid(STALE));
        }
        self.check_cancel()?;
        publish(&temporary, path)
    }

    fn check_cancel(&self) -> Result<(), ExportError> {
        if self.cancel.is_cancelled() {
            Err(ExportError::Cancelled)
        } else {
            Ok(())
        }
    }
}

fn publish(temporary: &Path, path: &Path) -> Result<(), ExportError> {
    // Publish only a complete file, on the same volume as the destination.
    std::fs::File::open(temporary)?.sync_all()?;
    std::fs::rename(temporary, path)?;
    Ok(())
}

fn invalid(message: &str) -> ExportError {
    ExportError::Validation(message.to_owned())
}

fn resolve(session: &LiveSession, spec: &Spec) -> Option<Vec<ExportRelation>> {
    if !spec.owner.batch_export
        || navigator_objects::attachment(session).as_ref() != Some(&spec.owner)
        || spec.tables.is_empty()
        || spec.columns.as_ref().is_some_and(|columns| {
            spec.tables.len() != 1
                || spec.mode != BatchExportMode::DataOnly
                || columns.is_empty()
                || columns.iter().collect::<HashSet<_>>().len() != columns.len()
        })
    {
        return None;
    }
    let mut seen = HashSet::new();
    spec.tables
        .iter()
        .map(|table| {
            if !seen.insert(table) {
                return None;
            }
            session
                .table_targets
                .export_relation(&spec.database, table)
                .cloned()
        })
        .collect()
}

pub(super) fn destination(live: &Mutex<LiveSession>, spec: &Spec) -> Result<Destination, String> {
    let session = live.lock().map_err(|_| UNAVAILABLE.to_owned())?;
    let relations = resolve(&session, spec).ok_or_else(|| STALE.to_owned())?;
    let request = shared_request(spec, &relations);
    let zipped = export::export_uses_zip(&request);
    Ok(Destination {
        file_name: export::default_export_name(&request, zipped),
        extension: export::default_export_extension(&request, zipped),
    })
}

fn shared_request(spec: &Spec, relations: &[ExportRelation]) -> ExportTablesRequest {
    use export::{DataFormat as Format, ExportMode as Mode};
    let mode = match spec.mode {
        BatchExportMode::StructureOnly => Mode::StructureOnly,
        BatchExportMode::DataOnly => Mode::DataOnly,
        BatchExportMode::DataAndStructure => Mode::DataAndStructure,
    };
    let data_format = match spec.format {
        DataFormat::Csv => Format::Csv,
        DataFormat::Tsv => Format::Tsv,
        DataFormat::Json => Format::Json,
        DataFormat::Markdown => Format::Markdown,
        DataFormat::Xlsx => Format::Xlsx,
        DataFormat::Parquet => Format::Parquet,
        DataFormat::SqlInsert => Format::SqlInsert,
        DataFormat::SqlUpdate => Format::SqlUpdate,
    };
    let output_mode = match spec.output {
        OutputMode::Zip => export::OutputMode::Zip,
        OutputMode::Single => export::OutputMode::Single,
    };
    ExportTablesRequest {
        db_session_id: spec.owner.attachment_token.clone(),
        cancel_token: None,
        database_type: Some(spec.owner.engine.clone()),
        database: Some(spec.database.clone()),
        schema: None,
        mode,
        data_format,
        output_mode,
        tables: spec
            .tables
            .iter()
            .zip(relations)
            .map(|(table, relation)| TableExportInput {
                table_name: table.name.clone(),
                schema: relation.physical_schema.clone(),
                columns: spec.columns.clone().unwrap_or_default(),
                ddl: None,
                primary_key: None,
                source: Default::default(),
            })
            .collect(),
    }
}

pub(super) struct Source {
    driver: Arc<dyn DatabaseDriver>,
    handle: ConnectionHandle,
    cancel: CancelToken,
    current: Arc<AtomicUsize>,
}

impl Source {
    pub(super) fn new(driver: Arc<dyn DatabaseDriver>, handle: ConnectionHandle, cancel: CancelToken) -> Self {
        Self { driver, handle, cancel, current: Arc::new(AtomicUsize::new(0)) }
    }
}

#[async_trait::async_trait]
impl ExportSource for Source {
    async fn resolve_source(
        &self,
        _: &str,
    ) -> Result<(Arc<dyn DatabaseDriver>, bool, bool), ExportError> {
        Ok((self.driver.clone(), true, true))
    }

    async fn stream_query(
        &self,
        _: &str,
        sql: &str,
        target: SqlTarget<'_>,
        callback: QueryStreamCallback,
    ) -> Result<(), ExportError> {
        self.current.fetch_add(1, Ordering::Relaxed);
        tokio::select! {
            result = self.driver.query_stream_at(&self.handle, sql, None, target, callback) => {
                result.map_err(|_| invalid("Could not stream a selected table."))
            }
            _ = wait_for_cancel(&self.cancel) => Err(ExportError::Cancelled),
        }
    }
}

async fn wait_for_cancel(cancel: &CancelToken) {
    while !cancel.is_cancelled() {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

struct Events {
    progress: SyncSender<Progress>,
    current: Arc<AtomicUsize>,
}

impl ExportEvents for Events {
    fn progress_callback(&self) -> Arc<dyn Fn(ExportProgressEvent) + Send + Sync> {
        let progress = self.progress.clone();
        let current = self.current.clone();
        Arc::new(move |event| {
            let _ = progress.try_send(Progress {
                current: current.load(Ordering::Relaxed),
                rows_written: event.rows_written,
            });
        })
    }
}
