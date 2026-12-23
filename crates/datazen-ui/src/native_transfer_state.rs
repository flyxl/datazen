//! SQLite endpoint selection and results for the live native tools.
use crate::components::migration::migration_endpoints_bar::SelectSlot;
use crate::state_def::AppState;
use datazen_ui_api::native_transfer::{
    NativeSchemaDiff, NativeSqlScope, NativeSyncHistoryRecovery, NativeSyncHistoryReview,
    NativeSyncPreview, NativeTransferRequest, NativeTransferReview, SqliteReadComparison,
    SqliteSchemaCatalogFailure, TransferCatalog, TransferChoice, TransferEndpoint, TransferSide,
};
use datazen_ui_api::AdapterJob;
use std::collections::BTreeMap;

#[derive(Clone)]
pub(crate) struct MigrationSource {
    pub connection: String,
    pub database: String,
    pub schema: Option<String>,
}

#[derive(Default)]
pub(crate) struct EndpointState {
    pub active: Option<TransferChoice>,
    pub catalog: Option<TransferCatalog>,
    pub loading: bool,
    pub error: Option<String>,
    pub column: usize,
    epoch: u32,
    expected_named_identity: Option<String>,
    expected_database_catalog: Option<(String, Option<NativeSqlScope>)>,
    prefill_namespace: Option<(String, Option<String>)>,
    schema_request: bool,
    schema_file: Option<String>,
}

impl EndpointState {
    pub(crate) fn reserve_catalog_epoch(&mut self) -> u32 {
        self.epoch = self.epoch.wrapping_add(1);
        self.epoch
    }

    pub(crate) fn install_import_catalog(&mut self, catalog: Option<TransferCatalog>) {
        *self = Self {
            active: catalog.as_ref().map(|catalog| catalog.choice.clone()),
            catalog,
            epoch: self.epoch,
            ..Default::default()
        };
    }

    pub fn selected_column(&self) -> Option<&str> {
        self.catalog
            .as_ref()?
            .columns
            .get(self.column)
            .map(String::as_str)
    }

    pub(crate) fn endpoint(&self) -> Option<TransferEndpoint> {
        let catalog = self.catalog.as_ref()?;
        Some(TransferEndpoint {
            explicit_scope: catalog.choice.requested_scope.is_some(),
            connection_id: catalog.choice.connection_id.clone(),
            table: catalog.choice.table.clone()?,
            identity: catalog.identity.clone(),
            sql_scope: catalog.sql_scope.clone(),
        })
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum NativeTool {
    #[default]
    Transfer,
    SchemaDiff,
    SyncPreview,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum MigrationStep {
    #[default]
    Endpoints,
    Setup,
    Objects,
    Mapping,
    Compare,
    Plan,
    Deploy,
    Preview,
    Result,
}

pub(crate) enum MigrationHistoryLoad {
    Loading,
    Ready {
        rows: Vec<datazen_ui_api::native_transfer::NativeMigrationHistoryRow>,
        selected: Option<String>,
    },
    Error,
}

#[derive(Clone, Copy)]
pub(crate) enum SyncRecoveryScope {
    Restored,
    Review(NativeSyncHistoryReview),
    Reviewed,
}

#[derive(Default)]
pub(crate) struct NativeTransferState {
    pub(crate) limitations: Option<bool>,
    /// Context-menu source to apply after an async child-window connection
    /// inventory finishes loading.
    pub(crate) schema_config: crate::native_schema_config::SchemaConfigForm,
    pub(crate) schema_objects: crate::native_schema_objects_state::SchemaObjectsForm,
    pub(crate) schema_deployment: crate::native_schema_deploy_state::SchemaDeployForm,
    pub(crate) formal_sync: crate::native_data_sync_state::FormalSync,
    pub(crate) sync_jobs: Vec<datazen_ui_api::native_data_sync::ApplyJobReceipt>,
    pub(crate) sync_jobs_error: Option<String>,
    pub(crate) sync_explanation: crate::native_data_sync_explanation::Explanation,
    pub(crate) profiles: crate::native_migration_profiles::ProfileForm,
    pub(crate) source_selections: BTreeMap<String, crate::native_transfer_source::SourceDraft>,
    pub(crate) database_transfer: crate::native_database_transfer_state::DatabaseForm,
    pub(crate) sql_file: crate::native_transfer_sql_file::SqlFileForm,
    pub(crate) step: MigrationStep,
    pub(crate) endpoint_picker: Option<SelectSlot>,
    pub(crate) transfer_object_skipped: bool,
    pub(crate) sync_excluded_tables: std::collections::HashSet<String>,
    pub(crate) sync_profile_pairs: Option<Vec<datazen_ui_api::native_data_sync::TablePair>>,
    pub(crate) schema_tables: crate::native_schema_tables::SchemaTables,
    pub(crate) standalone_target_picker: bool,
    pub(crate) transfer_mapping_focus: Option<bool>,
    pub(crate) confirm_open: bool,
    pub(crate) operation_error_copy_until: Option<f64>,
    pub(crate) history: Option<MigrationHistoryLoad>,
    pub(crate) history_epoch: u64,
    pub(crate) history_reconciling: bool,
    pub(crate) history_reconcile_error: Option<&'static str>,
    pub(crate) sync_recovery_scope: Option<SyncRecoveryScope>,
    pub(crate) worker_error_epoch: Option<u32>,
    pub source: EndpointState,
    pub target: EndpointState,
    pub pairs: Vec<(String, String)>,
    pub mapping: crate::native_transfer_mapping::NativeColumnMapping,
    pub confirming: Option<NativeTransferRequest>,
    pub running: bool,
    pub reviewing: Option<NativeTransferRequest>,
    pub reviewed_transfer: Option<NativeTransferReview>,
    pub error: Option<String>,
    pub inserted: Option<u64>,
    pub tool: NativeTool,
    pub comparing_schema: bool,
    pub schema_error: Option<String>,
    pub schema_diff: Option<NativeSchemaDiff>,
    pub previewing_sync: bool,
    pub sync_error: Option<String>,
    pub sync_preview: Option<NativeSyncPreview>,
    sync_request_owner: Option<SqliteReadComparison>,
    pub(crate) compare_epoch: u32,
    epoch: u32,
}

impl NativeTransferState {
    pub(crate) fn tick_operation_error_copy(&mut self, now: f64) -> bool {
        if self
            .operation_error_copy_until
            .is_some_and(|until| now >= until)
        {
            self.operation_error_copy_until = None;
            return true;
        }
        false
    }

    pub fn side(&self, side: TransferSide) -> &EndpointState {
        match side {
            TransferSide::Source => &self.source,
            TransferSide::Target => &self.target,
        }
    }

    fn side_mut(&mut self, side: TransferSide) -> &mut EndpointState {
        match side {
            TransferSide::Source => &mut self.source,
            TransferSide::Target => &mut self.target,
        }
    }

    pub(crate) fn sqlite_transfer_catalog_lease(
        &self,
        side: TransferSide,
    ) -> Option<(u32, &TransferCatalog)> {
        self.named_sqlite_catalog_lease(NativeTool::Transfer, side)
    }

    pub(crate) fn named_sqlite_catalog_lease(
        &self,
        tool: NativeTool,
        side: TransferSide,
    ) -> Option<(u32, &TransferCatalog)> {
        let endpoint = self.side(side);
        let catalog = endpoint.catalog.as_ref()?;
        if self.tool != tool
            || self.busy()
            || endpoint.loading
            || endpoint.error.is_some()
            || catalog.identity.is_empty()
            || catalog.sql_scope.is_some()
            || endpoint.active.as_ref() != Some(&catalog.choice)
        {
            return None;
        }
        Some((endpoint.epoch, catalog))
    }

    pub(crate) fn schema_catalog_retry_owner(
        &self,
        side: TransferSide,
    ) -> Option<(u32, TransferChoice, String)> {
        let endpoint = self.side(side);
        if self.tool != NativeTool::SchemaDiff
            || self.busy()
            || endpoint.loading
            || endpoint.error.is_none()
        {
            return None;
        }
        Some((
            endpoint.epoch,
            endpoint.active.clone()?,
            endpoint.schema_file.clone()?,
        ))
    }

    pub fn busy(&self) -> bool {
        self.confirming.is_some()
            || self.reviewing.is_some()
            || self.running
            || self.comparing_schema
            || self.previewing_sync
            || self.history_reconciling
            || self.database_transfer.busy()
            || self.sql_file.busy()
            || self.schema_deployment.busy()
            || self.schema_objects.busy()
            || self.schema_config.importing()
            || self.formal_sync.busy()
    }

    pub(crate) fn migration_history_pending(&self) -> bool {
        matches!(self.history, Some(MigrationHistoryLoad::Loading)) || self.history_reconciling
    }

    pub(crate) fn needs_sync_scope_review(&self) -> bool {
        matches!(self.sync_recovery_scope, Some(SyncRecoveryScope::Review(_)))
    }

    pub(crate) fn can_review_sync_scope(&self) -> bool {
        self.tool == NativeTool::SyncPreview
            && self.needs_sync_scope_review()
            && !self.busy()
            && !self.source.loading
            && !self.target.loading
            && self.comparison_request().is_ok()
    }

    pub(crate) fn restore_sync_history_scope(&mut self, recovery: NativeSyncHistoryRecovery) {
        use NativeSyncHistoryRecovery::{Restored, ReviewScope};
        let (source, target, scope) = match recovery {
            Restored { source, target } => {
                (Some(source), Some(target), SyncRecoveryScope::Restored)
            }
            ReviewScope {
                source,
                target,
                reason,
            } => (source, target, SyncRecoveryScope::Review(reason)),
        };
        for (endpoint, catalog) in [(&mut self.source, source), (&mut self.target, target)] {
            *endpoint = EndpointState {
                active: catalog.as_ref().map(|catalog| catalog.choice.clone()),
                catalog,
                epoch: endpoint.epoch.wrapping_add(1),
                ..Default::default()
            };
        }
        self.pairs.clear();
        self.mapping = Default::default();
        self.error = None;
        self.inserted = None;
        self.reset_schema_selection();
        self.schema_diff = None;
        self.schema_error = None;
        self.sync_preview = None;
        self.sync_error = None;
        self.sync_excluded_tables.clear();
        self.sync_profile_pairs = None;
        self.source_selections.clear();
        self.sync_recovery_scope = Some(scope);
        self.sync_request_owner = None;
        if self.source.catalog.is_some() && self.target.catalog.is_some() {
            self.step = MigrationStep::Objects;
        }
    }

    pub fn read_completed(
        &mut self,
        epoch: u32,
        side: TransferSide,
        result: Result<TransferCatalog, String>,
    ) {
        if self.schema_config.awaiting_catalog(side, epoch) {
            self.schema_config.receive_catalog(side, epoch, result);
            return;
        }
        let needs_scope = self.tool == NativeTool::SyncPreview && self.needs_sync_scope_review();
        let endpoint = self.side_mut(side);
        if epoch != endpoint.epoch || !endpoint.loading || endpoint.schema_request {
            return;
        }
        endpoint.loading = false;
        let expected = endpoint.expected_named_identity.take();
        let expected_database = endpoint.expected_database_catalog.take();
        let prefill_namespace = endpoint.prefill_namespace.take();
        match result {
            Ok(catalog)
                if prefill_namespace.is_some_and(|(database, schema)| {
                    !catalog.sql_scope.as_ref().is_some_and(|scope| {
                        scope.database == database
                            && schema
                                .as_ref()
                                .is_none_or(|name| scope.schema.as_ref() == Some(name))
                    })
                }) =>
            {
                endpoint.error =
                    Some(crate::i18n::t("migration.prefillScopeUnavailable").to_owned());
            }
            Ok(catalog)
                if expected.as_ref().is_some_and(|id| id != &catalog.identity)
                    || (expected.is_some()
                        && (endpoint.active.as_ref() != Some(&catalog.choice)
                            || catalog.sql_scope.is_some())) =>
            {
                endpoint.error = Some(
                    "The selected SQLite file or table changed. Select the connection again."
                        .into(),
                );
            }
            Ok(catalog)
                if expected_database.is_some_and(|(identity, scope)| {
                    catalog.identity != identity
                        || catalog.sql_scope != scope
                        || endpoint.active.as_ref() != Some(&catalog.choice)
                }) =>
            {
                endpoint.error = Some(
                    "The selected database scope changed. Reopen the connection to review its tables.".into(),
                );
            }
            Ok(mut catalog) => {
                if needs_scope
                    && endpoint
                        .active
                        .as_ref()
                        .is_some_and(|choice| choice.table.is_none())
                {
                    catalog.choice.table = None;
                    catalog.columns.clear();
                }
                endpoint.active = Some(catalog.choice.clone());
                endpoint.catalog = Some(catalog);
            }
            Err(error) => endpoint.error = Some(error),
        }
        if self.tool == NativeTool::Transfer
            && self.step == MigrationStep::Mapping
            && !self.sql_file.active
            && !self.mapping.open
        {
            self.toggle_mapping_editor();
        }
    }

    pub fn schema_catalog_read_completed(
        &mut self,
        epoch: u32,
        side: TransferSide,
        result: Result<TransferCatalog, SqliteSchemaCatalogFailure>,
    ) {
        if self.schema_config.awaiting_catalog(side, epoch) {
            self.schema_config
                .receive_catalog(side, epoch, result.map_err(|error| error.message));
            return;
        }
        let endpoint = self.side_mut(side);
        if epoch != endpoint.epoch || !endpoint.loading || !endpoint.schema_request {
            return;
        }
        endpoint.loading = false;
        endpoint.schema_request = false;
        let expected = endpoint.schema_file.take();
        match result {
            Ok(catalog)
                if endpoint.active.as_ref().is_some_and(|choice| {
                    choice.connection_id == catalog.choice.connection_id
                        && choice
                            .table
                            .as_ref()
                            .is_none_or(|table| catalog.choice.table.as_ref() == Some(table))
                }) && !catalog.identity.is_empty()
                    && catalog.sql_scope.is_none()
                    && expected
                        .as_ref()
                        .is_none_or(|file| file == &catalog.identity) =>
            {
                endpoint.active = Some(catalog.choice.clone());
                endpoint.catalog = Some(catalog);
            }
            Err(failure)
                if failure.retry_file.as_ref().is_none_or(|file| {
                    !file.is_empty() && expected.as_ref().is_none_or(|earlier| earlier == file)
                }) =>
            {
                endpoint.schema_file = failure.retry_file;
                endpoint.error = Some(failure.message);
            }
            _ => {
                endpoint.error = Some(
                    "Could not verify the selected SQLite file. Select the connection again."
                        .into(),
                )
            }
        }
    }

    pub fn run_completed(&mut self, epoch: u32, result: Result<u64, String>) {
        if epoch != self.epoch || !self.running {
            return;
        }
        self.running = false;
        match result {
            Ok(rows) => self.inserted = Some(rows),
            Err(error) => self.error = Some(error),
        }
    }

    pub fn review_completed(&mut self, epoch: u32, result: Result<NativeTransferReview, String>) {
        if epoch != self.epoch {
            return;
        }
        let Some(mut request) = self.reviewing.take() else {
            return;
        };
        match result {
            Ok(review) => {
                request.reviewed_schema = Some(review.fingerprint.clone());
                self.reviewed_transfer = Some(review);
                self.confirming = Some(request);
            }
            Err(error) => self.error = Some(error),
        }
    }

    pub(crate) fn embedded_schema_compared(
        &mut self,
        epoch: u32,
        result: Result<NativeSchemaDiff, String>,
    ) {
        if epoch != self.compare_epoch || !self.comparing_schema {
            return;
        }
        self.comparing_schema = false;
        match result {
            Ok(diff) => self.schema_diff = Some(diff),
            Err(error) => self.schema_error = Some(error),
        }
    }

    pub fn sync_completed(&mut self, epoch: u32, result: Result<NativeSyncPreview, String>) {
        if epoch != self.compare_epoch || !self.previewing_sync {
            return;
        }
        self.previewing_sync = false;
        let owner = self.sync_request_owner.take();
        if self.tool != NativeTool::SyncPreview
            || owner.is_none()
            || self.comparison_request().ok() != owner
        {
            self.sync_preview = None;
            self.sync_error = None;
            return;
        }
        match result {
            Ok(preview) => {
                self.sync_preview = Some(preview);
                self.sync_recovery_scope = None;
            }
            Err(error) => self.sync_error = Some(error),
        }
    }

    pub(crate) fn comparison_request(&self) -> Result<SqliteReadComparison, String> {
        let (Some(source), Some(target)) = (self.source.endpoint(), self.target.endpoint()) else {
            return Err("Select an existing source and target table.".into());
        };
        if source.identity == target.identity {
            return Err("Select two different SQLite files.".into());
        }
        if source.sql_scope.is_some() || target.sql_scope.is_some() {
            return Err("Select two SQLite files to compare.".into());
        }
        Ok(SqliteReadComparison { source, target })
    }

    pub fn step_column(&mut self, side: TransferSide) {
        if self.busy() {
            return;
        }
        let endpoint = self.side_mut(side);
        let size = endpoint
            .catalog
            .as_ref()
            .map_or(0, |catalog| catalog.columns.len());
        if size > 0 {
            endpoint.column = (endpoint.column + 1) % size;
        }
    }

    pub fn add_pair(&mut self) {
        if self.busy() {
            return;
        }
        let (Some(left), Some(right)) =
            (self.source.selected_column(), self.target.selected_column())
        else {
            self.error = Some("Select a column on each side.".into());
            return;
        };
        if self.pairs.iter().any(|(l, r)| l == left || r == right) {
            self.error = Some("Each column can be mapped once.".into());
            return;
        }
        self.pairs.push((left.to_owned(), right.to_owned()));
        self.error = None;
    }

    pub fn remove_pair(&mut self, index: usize) {
        if !self.busy() && index < self.pairs.len() {
            self.pairs.remove(index);
            self.error = None;
        }
    }

    fn review(&mut self) {
        if self.busy() {
            return;
        }
        self.worker_error_epoch = None;
        self.error = None;
        self.inserted = None;
        self.reviewed_transfer = None;
        let (Some(source), Some(target)) = (self.source.endpoint(), self.target.endpoint()) else {
            self.error = Some("Select an existing source and target table.".into());
            return;
        };
        if source.identity == target.identity {
            self.error = Some("Select two different SQLite files.".into());
        } else if self
            .target
            .catalog
            .as_ref()
            .is_some_and(|catalog| catalog.read_only)
        {
            self.error = Some("The target is read-only.".into());
        } else if self.pairs.is_empty() {
            self.error = Some("Add at least one column mapping.".into());
        } else {
            let source_selection = match self.source_selection(&source.table) {
                Ok(selection) => selection,
                Err(message) => {
                    self.error = Some(message.into());
                    return;
                }
            };
            let request = NativeTransferRequest {
                source,
                target,
                columns: self.pairs.clone(),
                options: datazen_ui_api::native_transfer::NativeDatabaseTransferOptions {
                    batch_size: self.profiles.transfer_options.batch_size,
                    stop_on_error: self.profiles.transfer_options.stop_on_error,
                },
                source_selection,
                reviewed_schema: None,
            };
            if request.source.sql_scope.is_some()
                || request.target.sql_scope.is_some()
                || matches!(self.step, MigrationStep::Mapping | MigrationStep::Preview)
            {
                self.reviewing = Some(request);
            } else {
                self.confirming = Some(request);
            }
        }
    }
}

impl AppState {
    pub(crate) fn native_transfer_error_scope(&self) -> bool {
        self.active == crate::types::Section::Tools
            && !self.native_tools_backup_open
            && self.native_transfer.tool == NativeTool::Transfer
            && self.desktop.supports_native_transfer()
    }

    pub(crate) fn retire_native_transfer_worker_error(&mut self) {
        self.native_transfer.worker_error_epoch = None;
    }

    pub(crate) fn finish_native_transfer_worker(
        &mut self,
        epoch: u32,
        result: Result<u64, String>,
    ) {
        let show_dialog = self.native_transfer_error_scope() && result.is_err();
        let transfer = &mut self.native_transfer;
        if transfer.running && transfer.epoch == epoch {
            transfer.worker_error_epoch = show_dialog.then_some(epoch);
        }
        transfer.run_completed(epoch, result);
    }

    pub(crate) fn choose_sqlite_transfer_table(
        &mut self,
        side: TransferSide,
        epoch: u32,
        identity: &str,
        choice: TransferChoice,
    ) {
        self.choose_named_sqlite_table(NativeTool::Transfer, side, epoch, identity, choice);
    }

    pub(crate) fn choose_named_sqlite_table(
        &mut self,
        tool: NativeTool,
        side: TransferSide,
        epoch: u32,
        identity: &str,
        choice: TransferChoice,
    ) {
        let Some((current, catalog)) = self.native_transfer.named_sqlite_catalog_lease(tool, side)
        else {
            return;
        };
        if current != epoch
            || catalog.identity != identity
            || catalog.choice.connection_id != choice.connection_id
            || catalog.choice == choice
            || !choice
                .table
                .as_ref()
                .is_some_and(|name| !name.is_empty() && catalog.tables.contains(name))
        {
            return;
        }
        if tool == NativeTool::SchemaDiff {
            self.choose_transfer_catalog(side, choice, false, None, Some(identity.to_owned()));
        } else {
            self.choose_transfer_catalog(side, choice, false, Some(identity.to_owned()), None);
        }
    }

    pub(crate) fn retry_schema_catalog(
        &mut self,
        side: TransferSide,
        lease: u32,
        choice: TransferChoice,
        file: String,
    ) {
        if self
            .native_transfer
            .schema_catalog_retry_owner(side)
            .as_ref()
            != Some(&(lease, choice.clone(), file.clone()))
        {
            return;
        }
        self.choose_transfer_catalog(side, choice, false, None, Some(file));
    }

    pub(crate) fn choose_transfer(&mut self, side: TransferSide, choice: TransferChoice) {
        let allow_sql = self.native_transfer.tool == NativeTool::Transfer
            || (self.native_transfer.tool == NativeTool::SyncPreview
                && self.desktop.supports_native_data_sync()
                && self.visible_connections().iter().any(|profile| {
                    profile.id == choice.connection_id && profile.engine != "sqlite"
                }))
            || (self.native_transfer.tool == NativeTool::SchemaDiff
                && self.desktop.supports_native_schema_deploy()
                && self.visible_connections().iter().any(|profile| {
                    profile.id == choice.connection_id
                        && matches!(profile.engine.as_str(), "postgresql" | "mysql")
                }));
        self.choose_transfer_catalog(side, choice, allow_sql, None, None);
    }

    pub(crate) fn prefill_migration_source(&mut self, source: MigrationSource) {
        let Some(profile) = self
            .visible_connections()
            .into_iter()
            .find(|profile| profile.id == source.connection)
        else {
            return;
        };
        let sqlite = profile.engine == "sqlite";
        if sqlite
            && (source.database != "main"
                || source
                    .schema
                    .as_deref()
                    .is_some_and(|schema| schema != "main"))
        {
            self.native_transfer.source.error =
                Some(crate::i18n::with_language(self.builtin_language(), || {
                    crate::i18n::t("migration.prefillScopeUnavailable").to_owned()
                }));
            return;
        }
        if !sqlite
            && (self.native_transfer.tool != NativeTool::SyncPreview
                || self.desktop.supports_native_data_sync())
        {
            self.choose_transfer(
                TransferSide::Source,
                TransferChoice {
                    requested_scope: Some(datazen_ui_api::native_transfer::NativeSqlScope {
                        engine: profile.engine.clone(),
                        database: source.database,
                        schema: source.schema,
                    }),
                    connection_id: source.connection,
                    table: None,
                },
            );
            return;
        }
        self.choose_migration_connection(TransferSide::Source, source.connection);
        if !sqlite && self.native_transfer.source.loading {
            self.native_transfer.source.prefill_namespace = Some((source.database, source.schema));
        }
    }

    pub(crate) fn choose_migration_namespace(
        &mut self,
        side: TransferSide,
        selection: String,
        schema: bool,
    ) {
        self.native_transfer.endpoint_picker = None;
        if side == TransferSide::Target {
            let selectable = match self.native_transfer.tool {
                NativeTool::SyncPreview => self.desktop.supports_native_data_sync(),
                NativeTool::Transfer => !schema && !self.native_transfer.sql_file.active,
                NativeTool::SchemaDiff => self.desktop.supports_native_schema_deploy(),
            };
            if !selectable {
                return;
            }
        }
        let Some(catalog) = self.native_transfer.side(side).catalog.as_ref() else {
            return;
        };
        let Some(mut scope) = catalog.sql_scope.clone() else {
            return;
        };
        if schema {
            if scope.schema.as_ref() == Some(&selection)
                || !catalog.scope_schemas.contains(&selection)
            {
                return;
            }
            scope.schema = Some(selection);
        } else {
            if scope.database == selection || !catalog.scope_databases.contains(&selection) {
                return;
            }
            scope.database = selection;
            scope.schema = None;
        }
        self.choose_transfer(
            side,
            TransferChoice {
                requested_scope: Some(scope),
                connection_id: catalog.choice.connection_id.clone(),
                table: None,
            },
        );
    }

    pub(crate) fn choose_migration_connection(
        &mut self,
        side: TransferSide,
        connection_id: String,
    ) {
        if self.native_transfer.tool == NativeTool::SyncPreview
            && side == TransferSide::Target
            && !connection_id.is_empty()
            && !self.native_sync_target_supported(&connection_id)
        {
            self.native_transfer.endpoint_picker = None;
            return;
        }
        let state = &mut self.native_transfer;
        state.endpoint_picker = None;
        if state.busy() {
            return;
        }
        if state
            .side(side)
            .catalog
            .as_ref()
            .is_some_and(|catalog| catalog.choice.connection_id == connection_id)
        {
            return;
        }
        if connection_id.is_empty() {
            state.schema_objects.clear();
            state.database_transfer = Default::default();
            self.desktop.discard_native_transfer_confirmation();
            if side == TransferSide::Source {
                state.source_selections.clear();
            }
            let endpoint = state.side_mut(side);
            *endpoint = EndpointState {
                epoch: endpoint.epoch.wrapping_add(1),
                ..Default::default()
            };
            state.mapping = Default::default();
            state.pairs.clear();
            state.error = None;
            state.inserted = None;
            state.reset_schema_selection();
            state.schema_diff = None;
            state.schema_error = None;
            state.sync_preview = None;
            state.sync_error = None;
        } else {
            self.choose_transfer(
                side,
                TransferChoice {
                    requested_scope: None,
                    connection_id,
                    table: None,
                },
            );
        }
    }

    fn choose_transfer_catalog(
        &mut self,
        side: TransferSide,
        choice: TransferChoice,
        allow_sql: bool,
        expected_identity: Option<String>,
        schema_file: Option<String>,
    ) {
        if self.native_transfer.busy() {
            return;
        }
        let expected_database_catalog = if self.using_database_transfer() && choice.table.is_some()
        {
            self.native_transfer
                .side(side)
                .catalog
                .as_ref()
                .filter(|catalog| catalog.choice.connection_id == choice.connection_id)
                .map(|catalog| (catalog.identity.clone(), catalog.sql_scope.clone()))
        } else {
            None
        };
        let endpoint_changed =
            self.native_transfer
                .side(side)
                .active
                .as_ref()
                .is_none_or(|active| {
                    active.connection_id != choice.connection_id
                        || active.requested_scope != choice.requested_scope
                });
        if self.native_transfer.tool == NativeTool::SchemaDiff {
            self.invalidate_schema_plan();
            if endpoint_changed {
                self.native_transfer.schema_objects.clear();
            }
        }
        if self.native_transfer.tool == NativeTool::SyncPreview {
            self.reset_formal_sync();
        }
        if side == TransferSide::Source && self.native_transfer.sql_file.active && endpoint_changed
        {
            self.native_transfer.sql_file.clear_tables();
        }
        let state = &mut self.native_transfer;
        if state.busy() {
            return;
        }
        if side == TransferSide::Source && endpoint_changed {
            state.source_selections.clear();
        }
        if endpoint_changed {
            state.database_transfer = Default::default();
        }
        state.pairs.clear();
        state.mapping = Default::default();
        state.error = None;
        state.inserted = None;
        state.reset_schema_selection();
        state.schema_diff = None;
        state.schema_error = None;
        state.sync_preview = None;
        state.sync_error = None;
        state.sync_excluded_tables.clear();
        state.sync_profile_pairs = None;
        if side == TransferSide::Source {
            state.transfer_object_skipped = false;
            state.sync_excluded_tables.clear();
            state.sync_profile_pairs = None;
        }
        state.standalone_target_picker = false;
        let schema_request = state.tool == NativeTool::SchemaDiff && !allow_sql;
        if state.tool == NativeTool::SyncPreview && state.sync_recovery_scope.is_some() {
            if !state.needs_sync_scope_review() {
                state.sync_recovery_scope = Some(SyncRecoveryScope::Review(
                    NativeSyncHistoryReview::UnavailableScope,
                ));
            }
        }
        let entry = state.side_mut(side);
        let epoch = entry.epoch.wrapping_add(1);
        *entry = EndpointState {
            active: Some(choice.clone()),
            loading: true,
            epoch,
            expected_named_identity: expected_identity.clone(),
            expected_database_catalog,
            schema_request,
            schema_file: schema_file.clone(),
            ..Default::default()
        };
        let job = if schema_request {
            AdapterJob::ReadSqliteSchemaCatalog {
                epoch,
                side,
                choice,
                expected_file: schema_file,
            }
        } else if let Some(expected_identity) = expected_identity {
            AdapterJob::ReadNamedSqliteTransferTable {
                epoch,
                side,
                choice,
                expected_identity,
            }
        } else {
            AdapterJob::ReadNativeTransfer {
                epoch,
                side,
                choice,
                allow_sql,
            }
        };
        if !self.desktop.begin_job(job) {
            if schema_request {
                state.schema_catalog_read_completed(
                    epoch,
                    side,
                    Err(SqliteSchemaCatalogFailure {
                        message: "Cannot start the catalog read. Select the connection again."
                            .into(),
                        retry_file: None,
                    }),
                );
            } else {
                state.read_completed(epoch, side, Err("Cannot start the catalog read.".into()));
            }
        }
    }

    pub(crate) fn set_native_tool(&mut self, tool: NativeTool) {
        if self.native_transfer.tool != tool {
            self.retire_native_migration_history();
            self.retire_native_transfer_worker_error();
        }
        let state = &mut self.native_transfer;
        if !state.busy() && !state.source.loading && !state.target.loading && state.tool != tool {
            for endpoint in [&mut state.source, &mut state.target] {
                // No catalog read is pending here. Retire callbacks from the
                // previous surface even if we later return to the same tool.
                endpoint.epoch = endpoint.epoch.wrapping_add(1);
                if tool != NativeTool::Transfer
                    && endpoint
                        .catalog
                        .as_ref()
                        .is_some_and(|c| c.sql_scope.is_some())
                {
                    *endpoint = EndpointState {
                        epoch: endpoint.epoch,
                        ..Default::default()
                    };
                    state.pairs.clear();
                }
            }
            // An intervening transfer can change the same table pair.
            state.sync_preview = None;
            state.sync_error = None;
            state.sync_recovery_scope = None;
            state.mapping = Default::default();
            state.source_selections.clear();
            state.step = MigrationStep::Endpoints;
            state.endpoint_picker = None;
            state.transfer_object_skipped = false;
            state.standalone_target_picker = false;
            state.confirm_open = false;
            state.schema_objects.clear();
            state.reset_schema_selection();
            state.tool = tool;
        }
    }

    pub(crate) fn compare_embedded_native_schema(&mut self) {
        let state = &mut self.native_transfer;
        if state.busy() || state.source.loading || state.target.loading {
            return;
        }
        state.schema_diff = None;
        state.schema_error = None;
        let request = match state.comparison_request() {
            Ok(request) => request,
            Err(error) => {
                state.schema_error = Some(error);
                return;
            }
        };
        state.compare_epoch = state.compare_epoch.wrapping_add(1);
        let epoch = state.compare_epoch;
        state.comparing_schema = true;
        if !self
            .desktop
            .begin_job(AdapterJob::CompareNativeSchema { epoch, request })
        {
            state
                .embedded_schema_compared(epoch, Err("Cannot start the schema comparison.".into()));
        }
    }

    pub(crate) fn confirm_native_sync_history_scope(&mut self) {
        let state = &mut self.native_transfer;
        if state.can_review_sync_scope() {
            state.sync_recovery_scope = Some(SyncRecoveryScope::Reviewed);
        }
    }

    pub(crate) fn preview_native_sync(&mut self) {
        let state = &mut self.native_transfer;
        if state.busy()
            || state.source.loading
            || state.target.loading
            || state.needs_sync_scope_review()
        {
            return;
        }
        state.sync_preview = None;
        state.sync_error = None;
        let request = match state.comparison_request() {
            Ok(request) => request,
            Err(error) => {
                state.sync_error = Some(error);
                return;
            }
        };
        state.compare_epoch = state.compare_epoch.wrapping_add(1);
        state.previewing_sync = true;
        state.sync_request_owner = Some(request.clone());
        if !self.desktop.begin_job(AdapterJob::PreviewNativeSync {
            epoch: state.compare_epoch,
            request,
        }) {
            state.sync_completed(
                state.compare_epoch,
                Err("Cannot start the data sync preview.".into()),
            );
        }
    }

    pub(crate) fn review_native_transfer(&mut self) {
        let state = &mut self.native_transfer;
        if state.busy() || state.source.loading || state.target.loading {
            return;
        }
        state.review();
        if let Some(request) = state.confirming.as_ref() {
            if !self.desktop.retain_native_transfer_confirmation(request) {
                state.confirming = None;
                state.error =
                    Some("The selected transfer scope changed. Review the transfer again.".into());
            }
            return;
        }
        let Some(request) = state.reviewing.clone() else {
            return;
        };
        state.epoch = state.epoch.wrapping_add(1);
        if !self.desktop.begin_job(AdapterJob::ReviewNativeTransfer {
            epoch: state.epoch,
            request,
        }) {
            state.review_completed(state.epoch, Err("Cannot start the transfer review.".into()));
        }
    }

    pub(crate) fn cancel_transfer_confirmation(&mut self) {
        self.native_transfer.confirming = None;
        self.native_transfer.database_transfer.discard_review();
        self.native_transfer.reviewed_transfer = None;
        self.desktop.discard_native_transfer_confirmation();
    }

    pub(crate) fn start_transfer(&mut self) {
        let state = &mut self.native_transfer;
        let Some(request) = state.confirming.take() else {
            return;
        };
        if state.step == MigrationStep::Preview {
            state.step = MigrationStep::Result;
        }
        state.worker_error_epoch = None;
        state.epoch = state.epoch.wrapping_add(1);
        state.running = true;
        if !self.desktop.begin_job(AdapterJob::RunNativeTransfer {
            epoch: state.epoch,
            request,
        }) {
            let epoch = state.epoch;
            self.finish_native_transfer_worker(
                epoch,
                Err("Cannot start the transfer worker.".into()),
            );
        }
    }
}
