//! Private, capability-bound detached read-only migration job lanes. Never reuses the main UI reply queue or SQL session.
use super::{live_sync, live_transfer, HostJob};
use datazen::connection::application::ConnectionService;
use datazen::execution::runtime::driver_registry::DriverRegistry;
use datazen::history::HistoryService;
use crate::history::migration_run_support::{read_native_migration_history, READ_ERROR};
use datazen_ui_api::native_transfer::{MigrationOperation, SqliteReadComparison, TransferChoice, TransferSide};
use datazen_ui_api::{
    AdapterDelivery, AdapterJob, ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter,
    Setting, TablePage, DESKTOP_NOT_IMPLEMENTED,
};
use std::sync::{mpsc, Arc, atomic::{AtomicBool, Ordering}};
use tokio::sync::mpsc::UnboundedSender;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tool { Sync, Schema }

impl Tool {
    fn operation(self) -> MigrationOperation {
        match self {
            Self::Sync => MigrationOperation::DataSync,
            Self::Schema => MigrationOperation::SchemaDiff,
        }
    }
}

enum Request {
    History { epoch: u64, operation: MigrationOperation },
    Catalog { epoch: u32, side: TransferSide, choice: TransferChoice },
    Table { epoch: u32, side: TransferSide, choice: TransferChoice, expected_identity: String },
    Preview { epoch: u32, request: SqliteReadComparison },
    SchemaCatalog { epoch: u32, side: TransferSide, choice: TransferChoice, expected_file: Option<String> },
    Compare { epoch: u32, request: SqliteReadComparison },
}

pub(super) struct Envelope {
    request: Request,
    reply: mpsc::Sender<AdapterDelivery>,
    alive: Arc<AtomicBool>,
}

impl Envelope {
    pub(super) async fn run(
        self, service: &ConnectionService, registry: &DriverRegistry, history: &HistoryService,
    ) {
        if !self.alive.load(Ordering::Acquire) { return; }
        let result = match self.request {
            Request::History { epoch, operation } => AdapterDelivery::NativeMigrationHistoryRead {
                epoch, operation, result: read_native_migration_history(history, operation).await,
            },
            Request::Catalog { epoch, side, choice } => AdapterDelivery::NativeTransferRead {
                epoch, side, result: live_transfer::catalog(service, registry, choice, false).await,
            },
            Request::Table { epoch, side, choice, expected_identity } => AdapterDelivery::NativeTransferRead {
                epoch, side, result: live_transfer::named_sqlite_catalog(service, registry, choice, &expected_identity).await,
            },
            Request::Preview { epoch, request } => AdapterDelivery::NativeSyncPreviewed {
                epoch, result: live_sync::preview(service, registry, request).await,
            },
            Request::SchemaCatalog { epoch, side, choice, expected_file } => AdapterDelivery::SqliteSchemaCatalogRead {
                epoch, side, result: live_transfer::schema_catalog(service, registry, choice, expected_file.as_deref()).await,
            },
            Request::Compare { epoch, request } => AdapterDelivery::NativeSchemaCompared {
                epoch, result: live_transfer::compare_schema(service, registry, request).await,
            },
        };
        if self.alive.load(Ordering::Acquire) { let _ = self.reply.send(result); }
    }

    pub(super) fn unavailable(self) {
        if !self.alive.load(Ordering::Acquire) { return; }
        let message = || "The Data Sync window worker could not start.".to_owned();
        let delivery = match self.request {
            Request::History { epoch, operation } => AdapterDelivery::NativeMigrationHistoryRead {
                epoch, operation, result: Err(READ_ERROR.into()),
            },
            Request::Catalog { epoch, side, .. } | Request::Table { epoch, side, .. } =>
                AdapterDelivery::NativeTransferRead { epoch, side, result: Err(message()) },
            Request::Preview { epoch, .. } =>
                AdapterDelivery::NativeSyncPreviewed { epoch, result: Err(message()) },
            Request::SchemaCatalog { epoch, side, .. } =>
                AdapterDelivery::SqliteSchemaCatalogRead { epoch, side, result: Err(live_transfer::schema_catalog_reselect()) },
            Request::Compare { epoch, .. } =>
                AdapterDelivery::NativeSchemaCompared { epoch, result: Err("The Schema Diff window worker could not start.".into()) },
        };
        let _ = self.reply.send(delivery);
    }
}

pub(super) struct Port {
    worker: UnboundedSender<HostJob>,
    reply: mpsc::Sender<AdapterDelivery>,
    answers: mpsc::Receiver<AdapterDelivery>,
    alive: Arc<AtomicBool>,
    profiles: Vec<ConnectionProfile>,
    settings: Vec<Setting>,
    tool: Tool,
}

impl Port {
    pub(super) fn new(worker: UnboundedSender<HostJob>, profiles: Vec<ConnectionProfile>, settings: Vec<Setting>, tool: Tool) -> Self {
        let (reply, answers) = mpsc::channel();
        Self { worker, reply, answers, alive: Arc::new(AtomicBool::new(true)), profiles, settings, tool }
    }

    fn admits_pair(&self, response: &SqliteReadComparison) -> bool {
        [&response.source, &response.target].iter().all(|endpoint|
            endpoint.sql_scope.is_none() && self.admits(&endpoint.connection_id))
    }

    fn admits(&self, id: &str) -> bool {
        self.profiles.iter().any(|profile| profile.engine == "sqlite" && profile.id == id)
    }
}

impl Drop for Port {
    fn drop(&mut self) { self.alive.store(false, Ordering::Release); }
}

impl DesktopAdapter for Port {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> { Ok(self.profiles.clone()) }
    fn read_ui_settings(&self) -> Result<Vec<Setting>, String> { Ok(self.settings.clone()) }
    fn supports_native_transfer(&self) -> bool { true }
    fn supports_native_migration_history(&self) -> bool { true }
    fn read_table_page(
        &mut self, _: &str, _: u32, _: u32, _: Option<&ColumnSort>, _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> { Err(DESKTOP_NOT_IMPLEMENTED.into()) }
    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }

    fn begin_job(&mut self, job: AdapterJob) -> bool {
        let request = match job {
            AdapterJob::ReadNativeMigrationHistory { epoch, operation }
                if operation == self.tool.operation() => Request::History { epoch, operation },
            AdapterJob::ReadNativeTransfer { epoch, side, choice, allow_sql: false }
                if self.tool == Tool::Sync && self.admits(&choice.connection_id) => Request::Catalog { epoch, side, choice },
            AdapterJob::ReadNamedSqliteTransferTable { epoch, side, choice, expected_identity }
                if self.admits(&choice.connection_id) => Request::Table { epoch, side, choice, expected_identity },
            AdapterJob::PreviewNativeSync { epoch, request }
                if self.tool == Tool::Sync && self.admits_pair(&request) => Request::Preview { epoch, request },
            AdapterJob::ReadSqliteSchemaCatalog { epoch, side, choice, expected_file }
                if self.tool == Tool::Schema && self.admits(&choice.connection_id) =>
                Request::SchemaCatalog { epoch, side, choice, expected_file },
            AdapterJob::CompareNativeSchema { epoch, request }
                if self.tool == Tool::Schema && self.admits_pair(&request) => Request::Compare { epoch, request },
            _ => return false,
        };
        self.worker.send(HostJob::DetachedSync(Envelope {
            request, reply: self.reply.clone(), alive: Arc::clone(&self.alive),
        })).is_ok()
    }

    fn poll_jobs(&mut self) -> Vec<AdapterDelivery> { self.answers.try_iter().collect() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detached_sync_ports_only_admit_owned_reads_and_never_share_replies() {
        let (worker, mut queue) = tokio::sync::mpsc::unbounded_channel();
        let fixtures = || vec![ConnectionProfile {
            id: "owned".into(), name: "Fixture".into(), engine: "sqlite".into(), host: None,
        }];
        let mut first = Port::new(worker.clone(), fixtures(), Vec::new(), Tool::Sync);
        let mut second = Port::new(worker, fixtures(), Vec::new(), Tool::Sync);
        let table = |id: &str| AdapterJob::ReadNamedSqliteTransferTable {
            epoch: 7, side: TransferSide::Source,
            choice: TransferChoice { connection_id: id.into(), table: Some("sample".into()) },
            expected_identity: "original-file".into(),
        };
        assert!(!first.begin_job(table("outside")));
        assert!(!first.begin_job(AdapterJob::ReadNativeTransfer {
            epoch: 1, side: TransferSide::Source, allow_sql: true,
            choice: TransferChoice { connection_id: "owned".into(), table: None },
        }));
        assert!(first.commit_cells("sample", &[]).is_err());
        assert!(first.begin_job(table("owned")));
        assert!(second.begin_job(table("owned")));
        let HostJob::DetachedSync(old) = queue.try_recv().unwrap() else { panic!("wrong job lane") };
        let HostJob::DetachedSync(current) = queue.try_recv().unwrap() else { panic!("wrong job lane") };
        assert!(matches!(&old.request, Request::Table { expected_identity, .. } if expected_identity == "original-file"));
        assert!(queue.try_recv().is_err());
        drop(first);
        assert!(!old.alive.load(Ordering::Acquire));
        old.unavailable();
        assert!(second.poll_jobs().is_empty());
        current.unavailable();
        assert!(matches!(second.poll_jobs().as_slice(),
            [AdapterDelivery::NativeTransferRead { epoch: 7, result: Err(_), .. }]));
    }

    #[test]
    fn detached_migration_history_accepts_only_its_own_operation_and_returns_only_to_origin() {
        let (worker, mut queue) = tokio::sync::mpsc::unbounded_channel();
        let mut sync = Port::new(worker.clone(), Vec::new(), Vec::new(), Tool::Sync);
        let mut schema = Port::new(worker, Vec::new(), Vec::new(), Tool::Schema);
        let read = |operation| AdapterJob::ReadNativeMigrationHistory { epoch: 3, operation };
        assert!(!sync.begin_job(read(MigrationOperation::SchemaDiff)));
        assert!(!schema.begin_job(read(MigrationOperation::DataTransfer)));
        assert!(schema.begin_job(read(MigrationOperation::SchemaDiff)));
        assert!(sync.begin_job(read(MigrationOperation::DataSync)));
        let HostJob::DetachedSync(schema_read) = queue.try_recv().unwrap() else { panic!("wrong job lane") };
        let HostJob::DetachedSync(sync_read) = queue.try_recv().unwrap() else { panic!("wrong job lane") };
        schema_read.unavailable();
        assert!(sync.poll_jobs().is_empty());
        sync_read.unavailable();
        for (port, operation) in [(&mut schema, MigrationOperation::SchemaDiff), (&mut sync, MigrationOperation::DataSync)] {
            assert!(matches!(
                port.poll_jobs().as_slice(),
                [AdapterDelivery::NativeMigrationHistoryRead { epoch: 3, operation: delivered, result: Err(error) }]
                    if *delivered == operation && error == READ_ERROR
            ));
        }
    }

}

#[cfg(test)]
#[test]
fn detached_schema_and_sync_have_disjoint_read_capabilities() {
    use datazen_ui_api::native_transfer::TransferEndpoint;
    let (worker, mut queue) = tokio::sync::mpsc::unbounded_channel();
    let profiles = || vec![ConnectionProfile {
        id: "owned".into(), name: "Fixture".into(), engine: "sqlite".into(), host: None,
    }];
    let mut schema = Port::new(worker.clone(), profiles(), Vec::new(), Tool::Schema);
    let mut sync = Port::new(worker, profiles(), Vec::new(), Tool::Sync);
    let catalog = || AdapterJob::ReadSqliteSchemaCatalog {
        epoch: 3, side: TransferSide::Source,
        choice: TransferChoice { connection_id: "owned".into(), table: None },
        expected_file: Some("same-fixture-file".into()),
    };
    let pair = || {
        let endpoint = || TransferEndpoint {
            connection_id: "owned".into(), table: "fixture".into(), identity: "same-fixture-file".into(),
            sql_scope: None,
        };
        SqliteReadComparison { source: endpoint(), target: endpoint() }
    };
    assert!(!sync.begin_job(catalog()));
    assert!(!sync.begin_job(AdapterJob::CompareNativeSchema { epoch: 3, request: pair() }));
    assert!(!schema.begin_job(AdapterJob::PreviewNativeSync { epoch: 3, request: pair() }));
    assert!(!schema.begin_job(AdapterJob::ReadNativeTransfer {
        epoch: 3, side: TransferSide::Source, allow_sql: false,
        choice: TransferChoice { connection_id: "owned".into(), table: None },
    }));
    assert!(schema.begin_job(catalog()));
    assert!(schema.begin_job(AdapterJob::CompareNativeSchema { epoch: 3, request: pair() }));
    let HostJob::DetachedSync(catalog) = queue.try_recv().unwrap() else { panic!("wrong job lane") };
    assert!(matches!(&catalog.request, Request::SchemaCatalog { expected_file: Some(file), .. } if file == "same-fixture-file"));
    let HostJob::DetachedSync(compare) = queue.try_recv().unwrap() else { panic!("wrong job lane") };
    assert!(matches!(&compare.request, Request::Compare { .. }));
    catalog.unavailable();
    compare.unavailable();
    assert!(sync.poll_jobs().is_empty());
    assert!(matches!(schema.poll_jobs().as_slice(), [
        AdapterDelivery::SqliteSchemaCatalogRead { epoch: 3, result: Err(_), .. },
        AdapterDelivery::NativeSchemaCompared { epoch: 3, result: Err(_) },
    ]));
}
