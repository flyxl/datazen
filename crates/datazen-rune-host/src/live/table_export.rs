use std::{
    io,
    path::Path,
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc::SyncSender,
        Arc,
    },
    time::Duration,
};

use datazen::{
    export::{
        self, DataFormat, ExportError, ExportEvents, ExportProgressEvent, ExportSource,
        ExportTablesRequest, TableExportInput, VerifiedSqlUpdateSource,
    },
    jobs::CancelToken,
};
use datazen_driver_api::{ConnectionHandle, DatabaseDriver, QueryStreamCallback, SqlTarget};
use datazen_ui_api::native_batch_export::{DataFormat as DialogFormat, Progress};
use tempfile::{NamedTempFile, TempDir};

use super::live_table_targets::TableTarget;

pub(super) struct StagedTable {
    pub(super) file: NamedTempFile,
    pub(super) rows: u64,
    _directory: TempDir,
}

enum Authority {
    Live(ConnectionHandle),
    #[cfg(unix)]
    Committed(Arc<crate::backend::committed_export::Lease>),
}

pub(super) struct Source {
    pub(super) driver: Arc<dyn DatabaseDriver>,
    authority: Authority,
    cancel: CancelToken,
    current: Arc<AtomicUsize>,
}

impl Source {
    pub(super) fn new(
        driver: Arc<dyn DatabaseDriver>,
        handle: ConnectionHandle,
        cancel: CancelToken,
    ) -> Self {
        Self {
            driver,
            authority: Authority::Live(handle),
            cancel,
            current: Arc::new(AtomicUsize::new(0)),
        }
    }

    #[cfg(unix)]
    pub(super) fn committed(
        driver: Arc<dyn DatabaseDriver>,
        lease: Arc<crate::backend::committed_export::Lease>,
        cancel: CancelToken,
    ) -> Self {
        Self {
            driver,
            authority: Authority::Committed(lease),
            cancel,
            current: Arc::new(AtomicUsize::new(0)),
        }
    }

    pub(super) fn live_handle(&self) -> Result<&ConnectionHandle, ExportError> {
        match &self.authority {
            Authority::Live(handle) => Ok(handle),
            #[cfg(unix)]
            Authority::Committed(_) => Err(ExportError::Validation(
                "A committed persistent snapshot cannot execute live SQL.".into(),
            )),
        }
    }

    pub(super) fn events(&self, progress: Option<SyncSender<Progress>>) -> impl ExportEvents {
        Events(progress, self.current.clone())
    }

    pub(super) async fn stage_table(
        &self,
        target: TableTarget,
        table: TableExportInput,
        format: DataFormat,
        destination: &Path,
        progress: Option<SyncSender<Progress>>,
        create_parent: bool,
    ) -> Result<StagedTable, ExportError> {
        let request = ExportTablesRequest {
            db_session_id: self.live_handle()?.id.clone(),
            cancel_token: None,
            database_type: Some(self.driver.driver_type()),
            database: Some(target.database),
            schema: target.schema,
            mode: export::ExportMode::DataOnly,
            data_format: format,
            output_mode: export::OutputMode::Single,
            tables: vec![table],
        };
        let (plans, _) = export::prepare_export(&request)?;
        match destination.symlink_metadata() {
            Ok(_) => return Err(io::Error::from(io::ErrorKind::AlreadyExists).into()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let parent = destination.parent().ok_or_else(|| {
            ExportError::Validation("The export destination is unavailable.".into())
        })?;
        if create_parent {
            std::fs::create_dir_all(parent)?;
        }
        let directory = tempfile::tempdir_in(parent)?;
        let output = NamedTempFile::new_in(directory.path())?.into_temp_path();
        let rows = export::run_single_export(
            &self.events(progress),
            self,
            &request,
            &plans,
            &output,
            &self.cancel,
        )
        .await?;
        let file = open_private_stage(output)?;
        file.as_file().sync_all()?;
        Ok(StagedTable {
            file,
            rows,
            _directory: directory,
        })
    }
}

pub(super) fn open_private_stage(path: tempfile::TempPath) -> io::Result<NamedTempFile> {
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)?;
    Ok(NamedTempFile::from_parts(file, path))
}

struct Events(Option<SyncSender<Progress>>, Arc<AtomicUsize>);

impl ExportEvents for Events {
    fn progress_callback(&self) -> Arc<dyn Fn(ExportProgressEvent) + Send + Sync> {
        let progress = self.0.clone();
        let current = self.1.clone();
        Arc::new(move |event| {
            if let Some(progress) = &progress {
                let _ = progress.try_send(Progress {
                    current: current.load(Ordering::Relaxed),
                    rows_written: event.rows_written,
                });
            }
        })
    }
}

pub(super) fn core_format(format: DialogFormat) -> DataFormat {
    match format {
        DialogFormat::Csv => DataFormat::Csv,
        DialogFormat::Tsv => DataFormat::Tsv,
        DialogFormat::Json => DataFormat::Json,
        DialogFormat::Markdown => DataFormat::Markdown,
        DialogFormat::Xlsx => DataFormat::Xlsx,
        DialogFormat::Parquet => DataFormat::Parquet,
        DialogFormat::SqlInsert => DataFormat::SqlInsert,
        DialogFormat::SqlUpdate => DataFormat::SqlUpdate,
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

    async fn verified_sql_update_source(
        &self,
        _: &str,
        table: &TableExportInput,
        target: SqlTarget<'_>,
    ) -> Result<VerifiedSqlUpdateSource, ExportError> {
        // Source is constructed only from the authorized Native table target
        // (Navigator attachment or Grid receipt), with the pinned physical
        // handle. Its callers supply the table or vetted filtered read, not
        // arbitrary UI SQL. Do not equate attachment token with handle ID.
        // The streaming target accessors normalize whitespace. Never accept
        // a different literal catalog/schema than the selected target when
        // asking the driver to prove key metadata.
        let database = target
            .database()
            .filter(|database| Some(*database) == target.database)
            .ok_or_else(|| {
                ExportError::Validation("SQL UPDATE requires an exact selected database.".into())
            })?;
        if target.schema() != target.schema {
            return Err(ExportError::Validation(
                "SQL UPDATE requires an exact selected schema.".into(),
            ));
        }
        if self.cancel.is_cancelled() {
            return Err(ExportError::Cancelled);
        }
        #[cfg(unix)]
        if let Authority::Committed(lease) = &self.authority {
            let port = lease
                .provider
                .committed_snapshot_export_port()
                .ok_or_else(|| {
                    ExportError::Validation(
                        "Committed persistent table export is unavailable.".into(),
                    )
                })?;
            return port
                .committed_export_schema(&lease.handle, &lease.identity, &table.table_name, target)
                .await
                .map_err(|_| {
                    ExportError::Validation(
                        "Could not verify the committed persistent table's primary key.".into(),
                    )
                });
        }
        let handle = self.live_handle()?;
        let relation_sql = self
            .driver
            .exact_table_read_relation(&table.table_name, target)
            .map_err(|_| {
                ExportError::Validation(
                    "Could not establish an exact selected table for SQL UPDATE export.".into(),
                )
            })?;
        tokio::select! {
            schema = self.driver.get_table_schema(handle, &table.table_name, database, target.schema()) => {
                schema.map(|schema| VerifiedSqlUpdateSource { schema, relation_sql }).map_err(|_| ExportError::Validation("Could not verify the selected table's primary key.".into()))
            }
            _ = wait_for_cancel(&self.cancel) => Err(ExportError::Cancelled),
        }
    }

    async fn stream_verified_table_read(
        &self,
        _: &str,
        read: datazen_driver_api::verified_table_read::VerifiedTableRead<'_>,
        callback: QueryStreamCallback,
    ) -> Result<(), ExportError> {
        self.current.fetch_add(1, Ordering::Relaxed);
        if self.cancel.is_cancelled() {
            return Err(ExportError::Cancelled);
        }
        let result = match &self.authority {
            Authority::Live(handle) => self
                .driver
                .stream_verified_table_read(handle, read, callback)
                .await
                .map_err(|_| ()),
            #[cfg(unix)]
            Authority::Committed(lease) => match lease.provider.committed_snapshot_export_port() {
                Some(port) => port
                    .stream_committed_export(&lease.handle, &lease.identity, read, callback)
                    .await
                    .map_err(|_| ()),
                None => Err(()),
            },
        };
        if self.cancel.is_cancelled() {
            return Err(ExportError::Cancelled);
        }
        result.map_err(|_| {
            ExportError::Validation(
                "Could not verify and stream the selected physical table.".into(),
            )
        })
    }

    async fn stream_query(
        &self,
        _: &str,
        sql: &str,
        target: SqlTarget<'_>,
        callback: QueryStreamCallback,
    ) -> Result<(), ExportError> {
        let handle = self.live_handle()?;
        self.current.fetch_add(1, Ordering::Relaxed);
        tokio::select! {
            result = self.driver.query_stream_at(handle, sql, None, target, callback) => {
                result.map_err(|_| ExportError::Validation("Could not stream a selected table.".into()))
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

#[cfg(test)]
#[path = "table_export/sql_update_tests.rs"]
mod sql_update_tests;
