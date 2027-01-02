use super::{
    EndpointState, MigrationSource, MigrationStep, NativeTool, NativeTransferState, SyncRecoveryScope,
};
use crate::state_def::AppState;
use datazen_ui_api::{
    native_transfer::{
        FileSchemaCatalogFailure, NativeSyncHistoryReview, TransferCatalog, TransferChoice,
        TransferEndpoint, TransferSide,
    },
    AdapterJob,
};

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

impl NativeTransferState {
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

    pub(crate) fn named_file_catalog_lease(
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
        result: Result<TransferCatalog, FileSchemaCatalogFailure>,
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
}

impl AppState {
    pub(crate) fn choose_named_file_table(
        &mut self,
        tool: NativeTool,
        side: TransferSide,
        epoch: u32,
        identity: &str,
        choice: TransferChoice,
    ) {
        let Some((current, catalog)) = self.tools.native_transfer.named_file_catalog_lease(tool, side)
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
            .tools.native_transfer
            .schema_catalog_retry_owner(side)
            .as_ref()
            != Some(&(lease, choice.clone(), file.clone()))
        {
            return;
        }
        self.choose_transfer_catalog(side, choice, false, None, Some(file));
    }

    pub(crate) fn choose_transfer(&mut self, side: TransferSide, choice: TransferChoice) {
        let engines = self.desktop.native_migration_engines();
        let tool = self.tools.native_transfer.tool;
        let allow_sql = tool == NativeTool::Transfer
            || (self.migration_servers_enabled()
                && self.visible_profiles().iter().any(|profile| {
                    profile.id == choice.connection_id
                        && match tool {
                            NativeTool::SyncPreview => !engines.is_file(&profile.engine),
                            _ => engines.supports_server(&profile.engine),
                        }
                }));
        self.choose_transfer_catalog(side, choice, allow_sql, None, None);
    }

    pub(crate) fn prefill_migration_source(&mut self, source: MigrationSource) {
        let Some(profile) = self.visible_profile(&source.connection) else {
            return;
        };
        let engines = self.desktop.native_migration_engines();
        let file = engines.is_file(&profile.engine);
        if file && !engines.valid_file_scope(Some(&source.database), source.schema.as_deref()) {
            self.tools.native_transfer.source.error =
                Some(crate::i18n::with_language(self.builtin_language(), || {
                    crate::i18n::t("migration.prefillScopeUnavailable").to_owned()
                }));
            return;
        }
        if !file
            && (self.tools.native_transfer.tool != NativeTool::SyncPreview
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
        if !file && self.tools.native_transfer.source.loading {
            self.tools.native_transfer.source.prefill_namespace = Some((source.database, source.schema));
        }
    }

    pub(crate) fn choose_migration_namespace(
        &mut self,
        side: TransferSide,
        selection: String,
        schema: bool,
    ) {
        self.tools.native_transfer.endpoint_picker = None;
        if side == TransferSide::Target {
            let selectable = match self.tools.native_transfer.tool {
                NativeTool::SyncPreview => self.desktop.supports_native_data_sync(),
                NativeTool::Transfer => !schema && !self.tools.native_transfer.sql_file.active,
                NativeTool::SchemaDiff => self.desktop.supports_native_schema_deploy(),
            };
            if !selectable {
                return;
            }
        }
        let Some(catalog) = self.tools.native_transfer.side(side).catalog.as_ref() else {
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
        if self.tools.native_transfer.tool == NativeTool::SyncPreview
            && side == TransferSide::Target
            && !connection_id.is_empty()
            && !self.native_sync_target_supported(&connection_id)
        {
            self.tools.native_transfer.endpoint_picker = None;
            return;
        }
        let state = &mut self.tools.native_transfer;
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
        if self.tools.native_transfer.busy() {
            return;
        }
        let expected_database_catalog = if self.using_database_transfer() && choice.table.is_some()
        {
            self.tools.native_transfer
                .side(side)
                .catalog
                .as_ref()
                .filter(|catalog| catalog.choice.connection_id == choice.connection_id)
                .map(|catalog| (catalog.identity.clone(), catalog.sql_scope.clone()))
        } else {
            None
        };
        let endpoint_changed =
            self.tools.native_transfer
                .side(side)
                .active
                .as_ref()
                .is_none_or(|active| {
                    active.connection_id != choice.connection_id
                        || active.requested_scope != choice.requested_scope
                });
        if self.tools.native_transfer.tool == NativeTool::SchemaDiff {
            self.invalidate_schema_plan();
            if endpoint_changed {
                self.tools.native_transfer.schema_objects.clear();
            }
        }
        if self.tools.native_transfer.tool == NativeTool::SyncPreview {
            self.reset_formal_sync();
        }
        if side == TransferSide::Source && self.tools.native_transfer.sql_file.active && endpoint_changed
        {
            self.tools.native_transfer.sql_file.clear_tables();
        }
        let state = &mut self.tools.native_transfer;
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
            AdapterJob::ReadFileSchemaCatalog {
                epoch,
                side,
                choice,
                expected_file: schema_file,
            }
        } else if let Some(expected_identity) = expected_identity {
            AdapterJob::ReadNamedFileTransferTable {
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
                    Err(FileSchemaCatalogFailure {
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
}
