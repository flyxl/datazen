use std::collections::HashSet;
use std::path::Path;
use std::sync::mpsc::{self, Sender, SyncSender};
use std::sync::Mutex;

use datazen::export::{self, ExportError, ExportTablesRequest, TableExportInput};
use datazen::jobs::CancelToken;
use datazen_ui_api::native_batch_export::{
    BatchExportMode, DataFormat, Destination, Job, Outcome, OutputMode, Progress, Request, Spec,
};

use super::{
    live_table_targets::ExportRelation,
    navigator_objects,
    table_export::{core_format, Source},
    LiveSession,
};

pub(super) const UNAVAILABLE: &str = "The table export worker is unavailable.";
const STALE: &str = "The connection changed before the export could run.";

pub(super) struct Work {
    request: Request,
    committed: bool,
    cancel: CancelToken,
    progress: SyncSender<Progress>,
    reply: Sender<Outcome>,
}

impl Work {
    pub(super) fn new(request: Request) -> (Self, Job) {
        Self::new_with_authority(request, false)
    }

    #[cfg(unix)]
    pub(super) fn new_committed(request: Request) -> (Self, Job) {
        Self::new_with_authority(request, true)
    }

    fn new_with_authority(request: Request, committed: bool) -> (Self, Job) {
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
                committed,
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

    pub(super) async fn run(
        self,
        live: &Mutex<LiveSession>,
        #[cfg(unix)] backend: &crate::backend::HostSessionBackend,
        #[cfg(unix)] repository: Option<&crate::FileConnectionRepository>,
    ) {
        let result = if self.committed {
            #[cfg(unix)]
            {
                self.write_committed(live, backend, repository).await
            }
            #[cfg(not(unix))]
            {
                Err(invalid("Committed persistent table export is unavailable."))
            }
        } else {
            self.write(live).await
        };
        let outcome = match result {
            Ok(()) => Outcome::Saved,
            Err(ExportError::Cancelled) => Outcome::Aborted,
            Err(ExportError::Validation(error)) => Outcome::Failed(error),
            Err(ExportError::Io(error)) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                Outcome::Failed("The selected export destination already exists.".into())
            }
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
            (Source::new(driver, handle, self.cancel.clone()), relations)
        };
        let request = self.checked_request(&relations)?;
        let staged = self.stage(&source, &relations, request).await?;
        let session = live.lock().map_err(|_| invalid(UNAVAILABLE))?;
        if navigator_objects::attachment(&session).as_ref() != Some(&spec.owner) {
            return Err(invalid(STALE));
        }
        self.check_cancel()?;
        publish(staged.file, self.request.path.as_path())
    }

    fn checked_request(
        &self,
        relations: &[ExportRelation],
    ) -> Result<ExportTablesRequest, ExportError> {
        let export_request = shared_request(&self.request.spec, relations);
        let expected_extension = export::default_export_extension(
            &export_request,
            export::export_uses_zip(&export_request),
        );
        let path = self.request.path.as_path();
        export::validate_export_path(path)?;
        export::validate_export_format_extension(path, expected_extension)?;

        Ok(export_request)
    }

    async fn stage(
        &self,
        source: &Source,
        relations: &[ExportRelation],
        mut export_request: ExportTablesRequest,
    ) -> Result<StagedExport, ExportError> {
        let spec = &self.request.spec;
        let path = self.request.path.as_path();
        for (index, (table, relation)) in
            export_request.tables.iter_mut().zip(relations).enumerate()
        {
            self.check_cancel()?;
            if export_request.mode != export::ExportMode::DataOnly {
                let ddl = source
                    .driver
                    .execute_command(
                        source.live_handle()?,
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
        let output = tempfile::NamedTempFile::new_in(staging.path())?.into_temp_path();
        let events = source.events(Some(self.progress.clone()));
        if zipped {
            export::run_zip_export(
                &events,
                source,
                &export_request,
                &plans,
                &output,
                &self.cancel,
            )
            .await?;
        } else {
            export::run_single_export(
                &events,
                source,
                &export_request,
                &plans,
                &output,
                &self.cancel,
            )
            .await?;
        }
        self.check_cancel()?;
        Ok(StagedExport {
            file: super::table_export::open_private_stage(output)?,
            _directory: staging,
        })
    }

    #[cfg(unix)]
    async fn write_committed(
        &self,
        live: &Mutex<LiveSession>,
        backend: &crate::backend::HostSessionBackend,
        repository: Option<&crate::FileConnectionRepository>,
    ) -> Result<(), ExportError> {
        use std::sync::Arc;
        const UNPROVEN: &str =
            "The selected committed persistent export source changed or is unavailable.";
        self.check_cancel()?;
        let repository = repository.ok_or_else(|| invalid(UNPROVEN))?;
        let spec = &self.request.spec;
        let (relations, attachment, driver) = {
            let session = live.lock().map_err(|_| invalid(UNAVAILABLE))?;
            let relations = committed_relations(&session, spec).ok_or_else(|| invalid(UNPROVEN))?;
            let attachment = session
                .committed_export
                .clone()
                .ok_or_else(|| invalid(UNPROVEN))?;
            let driver = session.driver.clone().ok_or_else(|| invalid(UNPROVEN))?;
            (relations, attachment, driver)
        };
        let request = self.checked_request(&relations)?;
        match self.request.path.symlink_metadata() {
            Ok(_) => return Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists).into()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let scope = crate::host_connection_scope();
        let current_profile = || {
            repository
                .with_locked_export_profile(&scope, &spec.owner.connection, |config| {
                    attachment.matches(&config).then_some(config)
                })
                .map_err(|_| invalid(UNPROVEN))?
                .flatten()
                .ok_or_else(|| invalid(UNPROVEN))
        };
        let current_owner = |session: &LiveSession| {
            committed_relations(session, spec).is_some()
                && session
                    .committed_export
                    .as_ref()
                    .is_some_and(|current| Arc::ptr_eq(current, &attachment))
        };
        let config = current_profile()?;
        self.check_cancel()?;
        let lease = backend
            .acquire_committed_export(&attachment, config, &spec.database)
            .await?;
        let source = Source::committed(driver, lease.clone(), self.cancel.clone());
        let staged = async {
            self.check_cancel()?;
            current_profile()?;
            if !live.lock().is_ok_and(|session| current_owner(&session)) {
                return Err(invalid(UNPROVEN));
            }
            self.stage(&source, &relations, request).await
        }
        .await;
        backend.close_committed_export(&lease).await?;
        let staged = staged?;
        self.check_cancel()?;
        repository
            .with_locked_export_profile(&scope, &spec.owner.connection, |config| {
                if !attachment.matches(&config) {
                    return Err(invalid(UNPROVEN));
                }
                let session = live.lock().map_err(|_| invalid(UNAVAILABLE))?;
                if !current_owner(&session) {
                    return Err(invalid(UNPROVEN));
                }
                self.check_cancel()?;
                publish(staged.file, self.request.path.as_path())
            })
            .map_err(|_| invalid(UNPROVEN))?
            .ok_or_else(|| invalid(UNPROVEN))?
    }

    fn check_cancel(&self) -> Result<(), ExportError> {
        if self.cancel.is_cancelled() {
            Err(ExportError::Cancelled)
        } else {
            Ok(())
        }
    }
}

struct StagedExport {
    file: tempfile::NamedTempFile,
    _directory: tempfile::TempDir,
}

fn publish(temporary: tempfile::NamedTempFile, path: &Path) -> Result<(), ExportError> {
    temporary.as_file().sync_all()?;
    temporary
        .persist_noclobber(path)
        .map_err(|error| ExportError::Io(error.error))?;
    Ok(())
}

#[cfg(test)]
#[path = "navigator_batch_export/publish_tests.rs"]
mod publish_tests;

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

#[cfg(unix)]
fn supports_committed_relation(relation: &ExportRelation) -> bool {
    relation.physical_schema.is_none()
        && !relation.is_view
        && !relation.is_materialized_view
        && !relation.is_system_table
}

#[cfg(unix)]
pub(super) fn committed_target_attachment(
    live: &Mutex<LiveSession>,
    target: &datazen_ui_api::NativeStructureTarget,
) -> Option<std::sync::Arc<crate::backend::committed_export::Attachment>> {
    let session = live.lock().ok()?;
    let owner = navigator_objects::attachment(&session)?;
    if !owner.batch_export
        || owner.connection != target.connection
        || owner.generation != target.session
    {
        return None;
    }
    let relation = session.table_targets.export_relation(
        &target.database,
        &datazen_ui_api::native_batch_export::Relation {
            schema: target.schema.clone(),
            name: target.table.clone(),
        },
    )?;
    if !supports_committed_relation(relation) {
        return None;
    }
    session.committed_export.clone()
}

#[cfg(unix)]
fn committed_relations(session: &LiveSession, spec: &Spec) -> Option<Vec<ExportRelation>> {
    if session.committed_export.is_none()
        || spec.mode != BatchExportMode::DataOnly
        || spec.format != DataFormat::SqlUpdate
        || spec.output != OutputMode::Single
        || spec.tables.len() != 1
        || spec.columns.as_ref().is_none_or(Vec::is_empty)
    {
        return None;
    }
    let relations = resolve(session, spec)?;
    relations
        .iter()
        .all(supports_committed_relation)
        .then_some(relations)
}

#[cfg(unix)]
pub(super) fn committed_destination(live: &Mutex<LiveSession>, spec: &Spec) -> Result<(), String> {
    let session = live.lock().map_err(|_| UNAVAILABLE.to_owned())?;
    committed_relations(&session, spec).map(|_| ()).ok_or_else(|| {
        "Committed persistent export requires one ordinary table, all data and explicit SQL UPDATE.".into()
    })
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
    use export::ExportMode as Mode;
    let mode = match spec.mode {
        BatchExportMode::StructureOnly => Mode::StructureOnly,
        BatchExportMode::DataOnly => Mode::DataOnly,
        BatchExportMode::DataAndStructure => Mode::DataAndStructure,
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
        data_format: core_format(spec.format),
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
