//! Bind Core's export stream to a live driver handle and privately stage one file.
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
        ExportTablesRequest, TableExportInput,
    },
    jobs::CancelToken,
};
use datazen_driver_api::{ConnectionHandle, DatabaseDriver, QueryStreamCallback, SqlTarget};
use datazen_ui_api::native_batch_export::{DataFormat as DialogFormat, Progress};
use tempfile::{NamedTempFile, TempDir};

use super::live_table_targets::TableTarget;

/// Complete but unpublished. The caller must hold its still-valid attachment
/// through the no-clobber publication, not while streaming to this file.
pub(super) struct StagedTable {
    pub(super) file: NamedTempFile,
    pub(super) rows: u64,
    _directory: TempDir,
}

pub(super) struct Source {
    pub(super) driver: Arc<dyn DatabaseDriver>,
    pub(super) handle: ConnectionHandle,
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
            handle,
            cancel,
            current: Arc::new(AtomicUsize::new(0)),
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
            db_session_id: self.handle.id.clone(),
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
        let file = NamedTempFile::new_in(directory.path())?;
        let rows = export::run_single_export(
            &self.events(progress),
            self,
            &request,
            &plans,
            file.path(),
            &self.cancel,
        )
        .await?;
        file.as_file().sync_all()?;
        Ok(StagedTable {
            file,
            rows,
            _directory: directory,
        })
    }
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
