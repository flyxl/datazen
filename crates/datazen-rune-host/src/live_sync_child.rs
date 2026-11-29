//! A detached read-only Data Sync job lane. Never reuses the main UI reply queue or SQL session.
use super::{live_sync, live_transfer, HostJob};
use datazen::connection::application::ConnectionService;
use datazen::execution::runtime::driver_registry::DriverRegistry;
use datazen_ui_api::native_transfer::{SqliteReadComparison, TransferChoice, TransferSide};
use datazen_ui_api::{
    AdapterDelivery, AdapterJob, ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter,
    Setting, TablePage, DESKTOP_NOT_IMPLEMENTED,
};
use std::sync::{mpsc, Arc, atomic::{AtomicBool, Ordering}};
use tokio::sync::mpsc::UnboundedSender;

enum Request {
    Catalog { epoch: u32, side: TransferSide, choice: TransferChoice },
    Table { epoch: u32, side: TransferSide, choice: TransferChoice, expected_identity: String },
    Preview { epoch: u32, request: SqliteReadComparison },
}

pub(super) struct Envelope {
    request: Request,
    reply: mpsc::Sender<AdapterDelivery>,
    alive: Arc<AtomicBool>,
}

impl Envelope {
    pub(super) async fn run(self, service: &ConnectionService, registry: &DriverRegistry) {
        if !self.alive.load(Ordering::Acquire) { return; }
        let result = match self.request {
            Request::Catalog { epoch, side, choice } => AdapterDelivery::NativeTransferRead {
                epoch, side, result: live_transfer::catalog(service, registry, choice, false).await,
            },
            Request::Table { epoch, side, choice, expected_identity } => AdapterDelivery::NativeTransferRead {
                epoch, side, result: live_transfer::named_sqlite_catalog(service, registry, choice, &expected_identity).await,
            },
            Request::Preview { epoch, request } => AdapterDelivery::NativeSyncPreviewed {
                epoch, result: live_sync::preview(service, registry, request).await,
            },
        };
        if self.alive.load(Ordering::Acquire) { let _ = self.reply.send(result); }
    }

    pub(super) fn unavailable(self) {
        if !self.alive.load(Ordering::Acquire) { return; }
        let message = || "The Data Sync window worker could not start.".to_owned();
        let delivery = match self.request {
            Request::Catalog { epoch, side, .. } | Request::Table { epoch, side, .. } =>
                AdapterDelivery::NativeTransferRead { epoch, side, result: Err(message()) },
            Request::Preview { epoch, .. } =>
                AdapterDelivery::NativeSyncPreviewed { epoch, result: Err(message()) },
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
}

impl Port {
    pub(super) fn new(worker: UnboundedSender<HostJob>, profiles: Vec<ConnectionProfile>, settings: Vec<Setting>) -> Self {
        let (reply, answers) = mpsc::channel();
        Self { worker, reply, answers, alive: Arc::new(AtomicBool::new(true)), profiles, settings }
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
    fn read_table_page(
        &mut self, _: &str, _: u32, _: u32, _: Option<&ColumnSort>, _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> { Err(DESKTOP_NOT_IMPLEMENTED.into()) }
    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }

    fn begin_job(&mut self, job: AdapterJob) -> bool {
        let request = match job {
            AdapterJob::ReadNativeTransfer { epoch, side, choice, allow_sql: false }
                if self.admits(&choice.connection_id) => Request::Catalog { epoch, side, choice },
            AdapterJob::ReadNamedSqliteTransferTable { epoch, side, choice, expected_identity }
                if self.admits(&choice.connection_id) => Request::Table { epoch, side, choice, expected_identity },
            AdapterJob::PreviewNativeSync { epoch, request }
                if [&request.source, &request.target].iter().all(|endpoint|
                    endpoint.sql_scope.is_none() && self.admits(&endpoint.connection_id)) =>
                Request::Preview { epoch, request },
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
        let mut first = Port::new(worker.clone(), fixtures(), Vec::new());
        let mut second = Port::new(worker, fixtures(), Vec::new());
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
}
