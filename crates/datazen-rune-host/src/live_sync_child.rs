//! Private, capability-bound detached migration job lanes. Never reuses the main UI reply queue or SQL session.

use datazen_ui_api::ports::TransferPort;
#[path = "live_sync_child/worker.rs"]
mod worker;
use super::{live_data_sync, live_database_transfer, live_migration_profiles};
use super::{live_sql_transfer, live_sync, live_sync_recovery, live_transfer, HostJob};
use datazen_driver_bundle::file as local_db;
use datazen_ui_api::native_data_sync;
use datazen_ui_api::native_database_transfer;
use datazen_ui_api::native_migration_profiles as migration_profiles;
use datazen_ui_api::native_schema_deploy::{
    DeployRequest, PlanRequest, SchemaEndpoints, UnifiedDeployRequest, UnifiedPlanRequest,
};
#[path = "live_data_sync_explain.rs"]
mod data_sync_explain;
#[path = "live_schema_deploy.rs"]
mod schema_deploy;
#[path = "live_schema_objects.rs"]
mod schema_objects;
use datazen_ui_api::native_transfer::{
    FileReadComparison, MigrationOperation, NativeMigrationHistoryRow, NativeSqlFileDestination,
    NativeSqlFileTransferRequest, NativeSyncHistoryError, NativeTransferRequest, TransferChoice,
    TransferEndpoint, TransferSide,
};
use datazen_ui_api::{
    AdapterDelivery, AdapterJob, ConnectionProfile, DesktopAdapter, Setting, DESKTOP_NOT_IMPLEMENTED,
};
use schema_deploy::ReviewSlot;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc,
};
use tokio::sync::mpsc::UnboundedSender;

use super::live_transfer_sql_file::{self, FileAuthorization};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tool {
    Sync,
    Schema,
    Transfer,
}

impl Tool {
    fn operation(self) -> MigrationOperation {
        match self {
            Self::Sync => MigrationOperation::DataSync,
            Self::Schema => MigrationOperation::SchemaDiff,
            Self::Transfer => MigrationOperation::DataTransfer,
        }
    }

    pub(super) fn supports_engine(self, engine: &str) -> bool {
        match self {
            Self::Sync => live_data_sync::supported_engine(engine),
            Self::Schema | Self::Transfer => {
                datazen_driver_api::registered_migration_targets().contains(&engine)
            }
        }
    }
}

enum Request {
    SyncJobs,
    SaveSchemaConfig {
        epoch: u64,
        endpoints: SchemaEndpoints,
        config: datazen_ui_api::native_schema_config::Config,
        destination: PathBuf,
    },
    History {
        epoch: u64,
        operation: MigrationOperation,
    },
    Profiles {
        epoch: u64,
        kind: migration_profiles::Kind,
        request: migration_profiles::Request,
        allowed: Vec<String>,
    },
    RecoverHistory {
        epoch: u64,
        run: NativeMigrationHistoryRow,
        allowed: Vec<String>,
    },
    Catalog {
        epoch: u32,
        side: TransferSide,
        choice: TransferChoice,
        allow_sql: bool,
        target_scope: super::live_sql_transfer::TargetScope,
    },
    SyncCatalog {
        epoch: u32,
        side: TransferSide,
        choice: TransferChoice,
    },
    DataSync {
        epoch: u64,
        request: native_data_sync::Request,
        session: Arc<live_data_sync::Session>,
        cancelled: Arc<AtomicBool>,
    },
    Table {
        epoch: u32,
        side: TransferSide,
        choice: TransferChoice,
        expected_identity: String,
    },
    Preview {
        epoch: u32,
        request: FileReadComparison,
    },
    SchemaCatalog {
        epoch: u32,
        side: TransferSide,
        choice: TransferChoice,
        expected_file: Option<String>,
    },
    Compare {
        epoch: u32,
        request: FileReadComparison,
    },
    SchemaObjects {
        epoch: u64,
        endpoints: SchemaEndpoints,
    },
    CompareUnifiedSchemaTable {
        epoch: u32,
        endpoints: SchemaEndpoints,
        source_table: String,
        target_table: String,
        target_exists: bool,
    },
    PrepareUnifiedSchemaPlan {
        epoch: u32,
        request: UnifiedPlanRequest,
        review: schema_objects::ReviewSlot,
    },
    DeployUnifiedSchemaPlan {
        epoch: u32,
        request: UnifiedDeployRequest,
        review: Box<schema_objects::Prepared>,
    },
    PrepareSchemaPlan {
        epoch: u32,
        request: PlanRequest,
        review: ReviewSlot,
    },
    DeploySchemaPlan {
        epoch: u32,
        request: DeployRequest,
        review: Box<schema_deploy::Prepared>,
    },
    ReviewTransfer {
        epoch: u32,
        request: NativeTransferRequest,
    },
    RunTransfer {
        epoch: u32,
        request: NativeTransferRequest,
    },
    DatabaseTransfer {
        epoch: u32,
        request: native_database_transfer::Request,
        session: Arc<live_database_transfer::Session>,
        cancelled: Arc<AtomicBool>,
    },
    ReviewSqlFile {
        epoch: u32,
        request: NativeSqlFileTransferRequest,
        path: PathBuf,
    },
    RunSqlFile {
        epoch: u32,
        request: NativeSqlFileTransferRequest,
        path: PathBuf,
        cancelled: Arc<AtomicBool>,
    },
}

pub(super) struct Envelope {
    request: Request,
    reply: mpsc::Sender<AdapterDelivery>,
    alive: Arc<AtomicBool>,
}

pub(super) struct Port {
    worker: UnboundedSender<HostJob>,
    reply: mpsc::Sender<AdapterDelivery>,
    answers: mpsc::Receiver<AdapterDelivery>,
    alive: Arc<AtomicBool>,
    profiles: Vec<ConnectionProfile>,
    settings: Vec<Setting>,
    data_dir: PathBuf,
    tool: Tool,
    transfer_confirmation: TransferConfirmation,
    schema_review: Option<ReviewSlot>,
    unified_schema_review: Option<schema_objects::ReviewSlot>,
    sql_file: FileAuthorization,
    sql_file_dialects: Vec<String>,
    data_sync: Arc<live_data_sync::Session>,
    explanation: Option<data_sync_explain::Worker>,
    database_transfer: Arc<live_database_transfer::Session>,
}

#[derive(Default)]
struct TransferConfirmation {
    reviewing: Option<(u32, NativeTransferRequest)>,
    approved: Option<NativeTransferRequest>,
}

impl TransferConfirmation {
    fn completed(
        &mut self,
        epoch: u32,
        result: &Result<datazen_ui_api::native_transfer::NativeTransferReview, String>,
    ) {
        if !self
            .reviewing
            .as_ref()
            .is_some_and(|(current, _)| *current == epoch)
        {
            return;
        }
        if let (Some((_, mut request)), Ok(review)) = (self.reviewing.take(), result) {
            request.reviewed_schema = Some(review.fingerprint.clone());
            self.approved = Some(request);
        }
    }
}

impl Port {
    pub(super) fn new(
        worker: UnboundedSender<HostJob>,
        profiles: Vec<ConnectionProfile>,
        settings: Vec<Setting>,
        data_dir: PathBuf,
        tool: Tool,
    ) -> Self {
        let (reply, answers) = mpsc::channel();
        Self {
            worker,
            reply,
            answers,
            alive: Arc::new(AtomicBool::new(true)),
            profiles,
            settings,
            data_dir,
            tool,
            transfer_confirmation: TransferConfirmation::default(),
            schema_review: None,
            unified_schema_review: None,
            sql_file: FileAuthorization::default(),
            sql_file_dialects: Vec::new(),
            data_sync: Arc::default(),
            explanation: None,
            database_transfer: Arc::default(),
        }
    }

    pub(super) fn with_data_sync_explanation(mut self, data_dir: PathBuf) -> Self {
        self.explanation = Some(data_sync_explain::Worker::new(data_dir));
        self
    }

    pub(super) fn with_sql_file_dialects(mut self, dialects: Vec<String>) -> Self {
        self.sql_file_dialects = dialects;
        self
    }

    fn admits_pair(&self, response: &FileReadComparison) -> bool {
        [&response.source, &response.target]
            .iter()
            .all(|endpoint| endpoint.sql_scope.is_none() && self.admits(&endpoint.connection_id))
    }

    fn admits(&self, id: &str) -> bool {
        self.profiles
            .iter()
            .any(|profile| local_db::supports(&profile.engine) && profile.id == id)
    }

    fn admits_schema(&self, endpoints: &SchemaEndpoints) -> bool {
        self.tool == Tool::Schema
            && [&endpoints.source, &endpoints.target]
                .into_iter()
                .all(|endpoint| {
                    self.profiles.iter().any(|profile| {
                        profile.id == endpoint.connection_id
                            && self.tool.supports_engine(&profile.engine)
                            && match &endpoint.sql_scope {
                                None => local_db::supports(&profile.engine),
                                Some(scope) => {
                                    scope.engine == profile.engine
                                        && !local_db::supports(&profile.engine)
                                }
                            }
                    })
                })
    }

    fn admits_data_sync(&self, request: &native_data_sync::Request) -> bool {
        if self.tool != Tool::Sync {
            return false;
        }
        let admits =
            |connection_id: &str,
             sql_scope: Option<&datazen_ui_api::native_transfer::NativeSqlScope>| {
                self.profiles.iter().any(|profile| {
                    profile.id == connection_id
                        && match sql_scope {
                            None => local_db::supports(&profile.engine),
                            Some(scope) => {
                                scope.engine == profile.engine
                                    && !local_db::supports(&scope.engine)
                                    && live_data_sync::supported_engine(&scope.engine)
                            }
                        }
                })
            };
        match request {
            native_data_sync::Request::InspectMappings { source, target, .. }
            | native_data_sync::Request::Compare { source, target, .. }
            | native_data_sync::Request::InspectTable { source, target, .. } => {
                admits(&source.connection_id, source.sql_scope.as_ref())
                    && admits(&target.connection_id, target.sql_scope.as_ref())
            }
            native_data_sync::Request::VerifyRecovery { source, target, .. } => {
                admits(&source.connection_id, source.sql_scope.as_ref())
                    && admits(&target.connection_id, target.sql_scope.as_ref())
            }
            _ => true,
        }
    }

    fn admits_transfer(&self, request: &NativeTransferRequest) -> bool {
        self.tool == Tool::Transfer
            && !request.columns.is_empty()
            && request.source.connection_id != request.target.connection_id
            && request.source.identity != request.target.identity
            && [&request.source, &request.target]
                .into_iter()
                .all(|endpoint| self.admits_transfer_endpoint(endpoint))
    }

    fn admits_transfer_endpoint(&self, endpoint: &TransferEndpoint) -> bool {
        self.tool == Tool::Transfer
            && self.profiles.iter().any(|profile| {
                profile.id == endpoint.connection_id
                    && match &endpoint.sql_scope {
                        Some(scope) => {
                            self.tool.supports_engine(&scope.engine)
                                && profile.engine == scope.engine
                                && !local_db::supports(&scope.engine)
                        }
                        None => local_db::supports(&profile.engine),
                    }
            })
    }
}

impl Drop for Port {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::Release);
        self.data_sync.discard();
        self.database_transfer.discard();
    }
}

datazen_ui_api::default_desktop_ports!(Port, except PreferencesPort, TransferPort);

impl datazen_ui_api::ports::ConnectionPort for Port {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(self.profiles.clone())
    }
}

impl datazen_ui_api::ports::PreferencesPort for Port {
    fn read_ui_settings(&self) -> Result<Vec<Setting>, String> {
        Ok(self.settings.clone())
    }
}

impl datazen_ui_api::ports::TablePort for Port {}

impl datazen_ui_api::ports::TransferPort for Port {
    fn migration_limitations_dismissed(&self, tool: MigrationOperation) -> bool {
        self.tool.operation() == tool
            && crate::settings::migration_limitations_dismissed(&self.data_dir, tool)
    }

    fn dismiss_migration_limitations(&mut self, tool: MigrationOperation) {
        if self.tool.operation() == tool {
            crate::settings::dismiss_migration_limitations(&self.data_dir, tool);
        }
    }

    fn begin_native_data_sync_explain(
        &mut self,
        epoch: u64,
        summary: datazen_ui_api::native_data_sync_explain::Summary,
    ) -> bool {
        self.explanation.as_mut().is_some_and(|worker| {
            worker.begin(epoch, summary, self.reply.clone(), Arc::clone(&self.alive))
        })
    }

    fn cancel_native_data_sync_explain(&mut self) {
        if let Some(worker) = &self.explanation {
            worker.cancel();
        }
    }

    fn supports_native_schema_deploy(&self) -> bool {
        self.tool == Tool::Schema
    }

    fn discard_native_schema_plan(&mut self) {
        self.schema_review = None;
        self.unified_schema_review = None;
    }

    fn native_migration_engines(&self) -> datazen_ui_api::native_transfer::MigrationEngines {
        live_transfer::engines()
    }

    fn supports_native_transfer(&self) -> bool {
        true
    }

    fn supports_native_database_transfer(&self) -> bool {
        self.tool == Tool::Transfer
    }

    fn cancel_native_database_transfer(&mut self) -> bool {
        self.database_transfer.cancel()
    }

    fn supports_native_transfer_sql_file(&self) -> bool {
        self.tool == Tool::Transfer
    }

    fn native_transfer_sql_dialects(&self) -> Vec<String> {
        self.sql_file_dialects.clone()
    }

    fn register_native_transfer_sql_file(
        &mut self,
        path: PathBuf,
    ) -> Result<NativeSqlFileDestination, String> {
        if !self.supports_native_transfer_sql_file() {
            return Err(DESKTOP_NOT_IMPLEMENTED.into());
        }
        let target = self.sql_file.pick(path)?;
        self.discard_native_transfer_confirmation();
        Ok(target)
    }

    fn discard_native_transfer_sql_file_review(&mut self) {
        self.sql_file.discard_review();
    }

    fn cancel_native_transfer_sql_file(&mut self) -> bool {
        self.sql_file.cancel()
    }

    fn supports_native_data_sync(&self) -> bool {
        self.tool == Tool::Sync
    }

    fn supports_native_data_sync_pair(&self, source: &str, target: &str) -> bool {
        (local_db::supports(source) && local_db::supports(target))
            || datazen::migration::data_sync::require_data_sync_family(source, target).is_ok()
    }

    fn cancel_native_data_sync(&mut self) {
        self.data_sync.cancel();
    }

    fn supports_native_migration_profiles(&self, kind: migration_profiles::Kind) -> bool {
        matches!(
            (self.tool, kind),
            (Tool::Transfer, migration_profiles::Kind::Transfer)
                | (Tool::Sync, migration_profiles::Kind::Sync)
                | (Tool::Schema, migration_profiles::Kind::Schema)
        )
    }

    fn supports_native_migration_history(&self) -> bool {
        true
    }

    fn retain_native_transfer_confirmation(&mut self, request: &NativeTransferRequest) -> bool {
        self.discard_native_transfer_confirmation();
        if !self.admits_transfer(request)
            || request.reviewed_schema.is_some()
            || request.source_selection.has_selection()
            || request.source.sql_scope.is_some()
            || request.target.sql_scope.is_some()
        {
            return false;
        }
        self.transfer_confirmation.approved = Some(request.clone());
        true
    }

    fn discard_native_transfer_confirmation(&mut self) {
        self.transfer_confirmation = TransferConfirmation::default();
        self.database_transfer.discard();
    }
}

impl DesktopAdapter for Port {
    fn begin_job(&mut self, job: AdapterJob) -> bool {
        let mut database_pending = None;
        let request = match job {
            AdapterJob::ReadNativeMigrationHistory { epoch, operation }
                if operation == self.tool.operation() =>
            {
                Request::History { epoch, operation }
            }
            AdapterJob::NativeMigrationProfiles {
                epoch,
                kind,
                request,
            } if self.supports_native_migration_profiles(kind) => Request::Profiles {
                epoch,
                kind,
                request,
                allowed: self
                    .profiles
                    .iter()
                    .filter(|profile| self.tool.supports_engine(&profile.engine))
                    .map(|profile| profile.id.clone())
                    .collect(),
            },
            AdapterJob::RecoverNativeSyncHistory { epoch, run } if self.tool == Tool::Sync => {
                Request::RecoverHistory {
                    epoch,
                    run,
                    allowed: self
                        .profiles
                        .iter()
                        .filter(|profile| local_db::supports(&profile.engine))
                        .map(|profile| profile.id.clone())
                        .collect(),
                }
            }
            AdapterJob::ReadNativeDataSyncJobs if self.tool == Tool::Sync => Request::SyncJobs,
            AdapterJob::NativeDataSync { epoch, request } if self.admits_data_sync(&request) => {
                let Some(cancelled) = self.data_sync.queue(&request) else {
                    return false;
                };
                Request::DataSync {
                    epoch,
                    request,
                    cancelled,
                    session: Arc::clone(&self.data_sync),
                }
            }
            AdapterJob::ReadNativeTransfer {
                epoch,
                side,
                choice,
                allow_sql: true,
            } if self.tool == Tool::Schema
                && self.profiles.iter().any(|profile| {
                    profile.id == choice.connection_id
                        && !local_db::supports(&profile.engine)
                        && self.tool.supports_engine(&profile.engine)
                }) =>
            {
                self.discard_native_schema_plan();
                Request::Catalog {
                    epoch,
                    side,
                    choice,
                    allow_sql: true,
                    target_scope: super::live_sql_transfer::TargetScope::Namespace,
                }
            }
            AdapterJob::ReadNativeTransfer {
                epoch,
                side,
                choice,
                allow_sql: true,
            } if self.tool == Tool::Sync
                && self.profiles.iter().any(|profile| {
                    profile.id == choice.connection_id
                        && !local_db::supports(&profile.engine)
                        && live_data_sync::supported_engine(&profile.engine)
                }) =>
            {
                self.data_sync.discard();
                Request::SyncCatalog {
                    epoch,
                    side,
                    choice,
                }
            }
            AdapterJob::ReadNativeTransfer {
                epoch,
                side,
                choice,
                allow_sql: false,
            } if self.tool == Tool::Sync && self.admits(&choice.connection_id) => {
                self.data_sync.discard();
                Request::Catalog {
                    epoch,
                    side,
                    choice,
                    allow_sql: false,
                    target_scope: super::live_sql_transfer::TargetScope::Fixed,
                }
            }
            AdapterJob::ReadNativeTransfer {
                epoch,
                side,
                choice,
                allow_sql: true,
            } if self.tool == Tool::Transfer
                && self.profiles.iter().any(|profile| {
                    profile.id == choice.connection_id && self.tool.supports_engine(&profile.engine)
                }) =>
            {
                self.discard_native_transfer_confirmation();
                self.sql_file.discard_review();
                Request::Catalog {
                    epoch,
                    side,
                    choice,
                    allow_sql: true,
                    target_scope: super::live_sql_transfer::TargetScope::Database,
                }
            }
            AdapterJob::ReadNamedFileTransferTable {
                epoch,
                side,
                choice,
                expected_identity,
            } if self.admits(&choice.connection_id) => {
                self.discard_native_transfer_confirmation();
                self.sql_file.discard_review();
                Request::Table {
                    epoch,
                    side,
                    choice,
                    expected_identity,
                }
            }
            AdapterJob::ReviewNativeTransfer { epoch, request }
                if self.admits_transfer(&request)
                    && request.reviewed_schema.is_none()
                    && request.source.sql_scope.is_some() == request.target.sql_scope.is_some() =>
            {
                self.discard_native_transfer_confirmation();
                self.transfer_confirmation.reviewing = Some((epoch, request.clone()));
                Request::ReviewTransfer { epoch, request }
            }
            AdapterJob::RunNativeTransfer { epoch, request }
                if self.admits_transfer(&request)
                    && self.transfer_confirmation.approved.as_ref() == Some(&request) =>
            {
                self.discard_native_transfer_confirmation();
                Request::RunTransfer { epoch, request }
            }
            AdapterJob::NativeDatabaseTransfer { epoch, request }
                if self.tool == Tool::Transfer =>
            {
                if let native_database_transfer::Request::Review(plan) = &request {
                    if ![&plan.source, &plan.target]
                        .into_iter()
                        .all(|endpoint| self.admits_transfer_endpoint(endpoint))
                    {
                        return false;
                    }
                    self.sql_file.discard_review();
                }
                let Some(cancelled) = self.database_transfer.queue() else {
                    return false;
                };
                database_pending = Some(cancelled.clone());
                Request::DatabaseTransfer {
                    epoch,
                    request,
                    session: self.database_transfer.clone(),
                    cancelled,
                }
            }
            AdapterJob::ReviewNativeTransferSqlFile { epoch, request }
                if self.admits_transfer_endpoint(&request.source) =>
            {
                let Some(path) = self.sql_file.prepare_review(epoch, &request) else {
                    return false;
                };
                self.discard_native_transfer_confirmation();
                Request::ReviewSqlFile {
                    epoch,
                    request,
                    path,
                }
            }
            AdapterJob::RunNativeTransferSqlFile { epoch, request }
                if self.admits_transfer_endpoint(&request.source) =>
            {
                let Some((path, cancelled)) = self.sql_file.claim(epoch, &request) else {
                    return false;
                };
                Request::RunSqlFile {
                    epoch,
                    request,
                    path,
                    cancelled,
                }
            }
            AdapterJob::PreviewNativeSync { epoch, request }
                if self.tool == Tool::Sync && self.admits_pair(&request) =>
            {
                Request::Preview { epoch, request }
            }
            AdapterJob::ReadFileSchemaCatalog {
                epoch,
                side,
                choice,
                expected_file,
            } if self.tool == Tool::Schema && self.admits(&choice.connection_id) => {
                self.discard_native_schema_plan();
                Request::SchemaCatalog {
                    epoch,
                    side,
                    choice,
                    expected_file,
                }
            }
            AdapterJob::CompareNativeSchema { epoch, request }
                if self.tool == Tool::Schema && self.admits_pair(&request) =>
            {
                self.discard_native_schema_plan();
                Request::Compare { epoch, request }
            }
            AdapterJob::SaveNativeSchemaConfig {
                epoch,
                endpoints,
                config,
                destination,
            } if self.admits_schema(&endpoints)
                && config.validate().is_ok()
                && config.source_connection_id == endpoints.source.connection_id
                && config.target_connection_id == endpoints.target.connection_id =>
            {
                Request::SaveSchemaConfig {
                    epoch,
                    endpoints,
                    config,
                    destination,
                }
            }
            AdapterJob::ReadNativeSchemaObjects { epoch, endpoints }
                if self.admits_schema(&endpoints) =>
            {
                self.discard_native_schema_plan();
                Request::SchemaObjects { epoch, endpoints }
            }
            AdapterJob::CompareNativeUnifiedSchemaTable {
                epoch,
                endpoints,
                source_table,
                target_table,
                target_exists,
            } if self.admits_schema(&endpoints) => {
                self.discard_native_schema_plan();
                Request::CompareUnifiedSchemaTable {
                    epoch,
                    endpoints,
                    source_table,
                    target_table,
                    target_exists,
                }
            }
            AdapterJob::PrepareNativeUnifiedSchemaPlan { epoch, request }
                if self.admits_schema(&request.endpoints) =>
            {
                self.discard_native_schema_plan();
                let review = schema_objects::ReviewSlot::default();
                self.unified_schema_review = Some(Arc::clone(&review));
                Request::PrepareUnifiedSchemaPlan {
                    epoch,
                    request,
                    review,
                }
            }
            AdapterJob::DeployNativeUnifiedSchemaPlan { epoch, request }
                if self.admits_schema(&request.plan.endpoints) =>
            {
                let Some(review) = self.unified_schema_review.as_ref().and_then(|review| {
                    let mut review = review.lock().ok()?;
                    if review.as_ref()?.admits(&request) {
                        review.take()
                    } else {
                        None
                    }
                }) else {
                    return false;
                };
                self.discard_native_schema_plan();
                Request::DeployUnifiedSchemaPlan {
                    epoch,
                    request,
                    review: Box::new(review),
                }
            }
            AdapterJob::PrepareNativeSchemaPlan { epoch, request }
                if self.supports_native_schema_deploy()
                    && self.admits_pair(&request.comparison) =>
            {
                self.discard_native_schema_plan();
                let review = ReviewSlot::default();
                self.schema_review = Some(Arc::clone(&review));
                Request::PrepareSchemaPlan {
                    epoch,
                    request,
                    review,
                }
            }
            AdapterJob::DeployNativeSchemaPlan { epoch, request }
                if self.supports_native_schema_deploy()
                    && self.admits_pair(&request.plan.comparison) =>
            {
                let Some(review) = self.schema_review.as_ref().and_then(|review| {
                    let mut review = review.lock().ok()?;
                    if review.as_ref()?.admits(&request) {
                        review.take()
                    } else {
                        None
                    }
                }) else {
                    return false;
                };
                self.discard_native_schema_plan();
                Request::DeploySchemaPlan {
                    epoch,
                    request,
                    review: Box::new(review),
                }
            }
            _ => return false,
        };
        let queued = self
            .worker
            .send(HostJob::DetachedSync(Envelope {
                request,
                reply: self.reply.clone(),
                alive: Arc::clone(&self.alive),
            }))
            .is_ok();
        if !queued {
            if let Some(cancelled) = database_pending {
                self.database_transfer.finish(&cancelled);
            }
            self.discard_native_schema_plan();
            self.discard_native_transfer_confirmation();
            self.sql_file.queue_failed();
            self.data_sync.queue_failed();
        }
        queued
    }

    fn poll_jobs(&mut self) -> Vec<AdapterDelivery> {
        let answers: Vec<_> = self.answers.try_iter().collect();
        for answer in &answers {
            match answer {
                AdapterDelivery::NativeTransferReviewed { epoch, result } => {
                    self.transfer_confirmation.completed(*epoch, result)
                }
                AdapterDelivery::NativeTransferSqlFileReviewed { epoch, result } => {
                    self.sql_file.review_completed(*epoch, result)
                }
                AdapterDelivery::NativeTransferSqlFileFinished { epoch, .. } => {
                    self.sql_file.completed(*epoch)
                }
                _ => {}
            }
        }
        answers
    }
}

#[cfg(test)]
#[path = "live_sync_child/tests.rs"]
mod tests;
