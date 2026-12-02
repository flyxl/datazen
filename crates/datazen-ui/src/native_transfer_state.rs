//! SQLite endpoint selection and results for the live native tools.
use crate::state_def::AppState;
use datazen_ui_api::native_transfer::{
    NativeSchemaDiff, NativeSyncPreview, NativeTransferRequest, SqliteReadComparison,
    SqliteSchemaCatalogFailure, TransferCatalog, TransferChoice, TransferEndpoint, TransferSide,
};
use datazen_ui_api::AdapterJob;

#[derive(Default)]
pub(crate) struct EndpointState {
    pub active: Option<TransferChoice>,
    pub catalog: Option<TransferCatalog>,
    pub loading: bool,
    pub error: Option<String>,
    pub column: usize,
    epoch: u32,
    expected_named_identity: Option<String>,
    schema_request: bool,
    schema_file: Option<String>,
}

impl EndpointState {
    pub fn selected_column(&self) -> Option<&str> {
        self.catalog
            .as_ref()?
            .columns
            .get(self.column)
            .map(String::as_str)
    }

    fn endpoint(&self) -> Option<TransferEndpoint> {
        let catalog = self.catalog.as_ref()?;
        Some(TransferEndpoint {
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

pub(crate) enum MigrationHistoryLoad {
    Loading,
    Ready {
        rows: Vec<datazen_ui_api::native_transfer::NativeMigrationHistoryRow>,
        selected: Option<String>,
    },
    Error,
}

#[derive(Default)]
pub(crate) struct NativeTransferState {
    pub(crate) history: Option<MigrationHistoryLoad>,
    pub(crate) history_epoch: u64,
    pub(crate) worker_error_epoch: Option<u32>,
    pub source: EndpointState,
    pub target: EndpointState,
    pub pairs: Vec<(String, String)>,
    pub mapping: crate::native_transfer_mapping::NativeColumnMapping,
    pub confirming: Option<NativeTransferRequest>,
    pub running: bool,
    pub reviewing: Option<NativeTransferRequest>,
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
    compare_epoch: u32,
    epoch: u32,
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

    pub(crate) fn sqlite_transfer_catalog_lease(&self, side: TransferSide) -> Option<(u32, &TransferCatalog)> {
        self.named_sqlite_catalog_lease(NativeTool::Transfer, side)
    }

    pub(crate) fn named_sqlite_catalog_lease(
        &self, tool: NativeTool, side: TransferSide,
    ) -> Option<(u32, &TransferCatalog)> {
        let endpoint = self.side(side);
        let catalog = endpoint.catalog.as_ref()?;
        if self.tool != tool || self.busy() || endpoint.loading || endpoint.error.is_some()
            || catalog.identity.is_empty() || catalog.sql_scope.is_some()
            || endpoint.active.as_ref() != Some(&catalog.choice)
        {
            return None;
        }
        Some((endpoint.epoch, catalog))
    }

    pub(crate) fn schema_catalog_retry_owner(&self, side: TransferSide) -> Option<(u32, TransferChoice, String)> {
        let endpoint = self.side(side);
        if self.tool != NativeTool::SchemaDiff || self.busy() || endpoint.loading || endpoint.error.is_none() {
            return None;
        }
        Some((endpoint.epoch, endpoint.active.clone()?, endpoint.schema_file.clone()?))
    }

    pub fn busy(&self) -> bool {
        self.confirming.is_some()
            || self.reviewing.is_some()
            || self.running
            || self.comparing_schema
            || self.previewing_sync
    }

    pub fn read_completed(
        &mut self,
        epoch: u32,
        side: TransferSide,
        result: Result<TransferCatalog, String>,
    ) {
        let endpoint = self.side_mut(side);
        if epoch != endpoint.epoch || !endpoint.loading || endpoint.schema_request {
            return;
        }
        endpoint.loading = false;
        let expected = endpoint.expected_named_identity.take();
        match result {
            Ok(catalog) if expected.as_ref().is_some_and(|id| id != &catalog.identity)
                || (expected.is_some() && (endpoint.active.as_ref() != Some(&catalog.choice) || catalog.sql_scope.is_some())) => {
                endpoint.error = Some("The selected SQLite file or table changed. Select the connection again.".into());
            }
            Ok(catalog) => {
                endpoint.active = Some(catalog.choice.clone());
                endpoint.catalog = Some(catalog);
            }
            Err(error) => endpoint.error = Some(error),
        }
    }

    pub fn schema_catalog_read_completed(
        &mut self, epoch: u32, side: TransferSide,
        result: Result<TransferCatalog, SqliteSchemaCatalogFailure>,
    ) {
        let endpoint = self.side_mut(side);
        if epoch != endpoint.epoch || !endpoint.loading || !endpoint.schema_request {
            return;
        }
        endpoint.loading = false;
        endpoint.schema_request = false;
        let expected = endpoint.schema_file.take();
        match result {
            Ok(catalog) if endpoint.active.as_ref().is_some_and(|choice| {
                choice.connection_id == catalog.choice.connection_id
                    && choice.table.as_ref().is_none_or(|table| catalog.choice.table.as_ref() == Some(table))
            }) && !catalog.identity.is_empty() && catalog.sql_scope.is_none()
                && expected.as_ref().is_none_or(|file| file == &catalog.identity) => {
                endpoint.active = Some(catalog.choice.clone());
                endpoint.catalog = Some(catalog);
            }
            Err(failure) if failure.retry_file.as_ref().is_none_or(|file| {
                !file.is_empty() && expected.as_ref().is_none_or(|earlier| earlier == file)
            }) => {
                endpoint.schema_file = failure.retry_file;
                endpoint.error = Some(failure.message);
            }
            _ => endpoint.error = Some("Could not verify the selected SQLite file. Select the connection again.".into()),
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

    pub fn review_completed(&mut self, epoch: u32, result: Result<String, String>) {
        if epoch != self.epoch {
            return;
        }
        let Some(mut request) = self.reviewing.take() else {
            return;
        };
        match result {
            Ok(fingerprint) => {
                request.reviewed_schema = Some(fingerprint);
                self.confirming = Some(request);
            }
            Err(error) => self.error = Some(error),
        }
    }

    pub fn schema_completed(&mut self, epoch: u32, result: Result<NativeSchemaDiff, String>) {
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
        if self.tool != NativeTool::SyncPreview || owner.is_none() || self.comparison_request().ok() != owner {
            self.sync_preview = None;
            self.sync_error = None;
            return;
        }
        match result {
            Ok(preview) => self.sync_preview = Some(preview),
            Err(error) => self.sync_error = Some(error),
        }
    }

    fn comparison_request(&self) -> Result<SqliteReadComparison, String> {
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
            let request = NativeTransferRequest {
                source,
                target,
                columns: self.pairs.clone(),
                reviewed_schema: None,
            };
            if request.source.sql_scope.is_some() || request.target.sql_scope.is_some() {
                self.reviewing = Some(request);
            } else {
                self.confirming = Some(request);
            }
        }
    }
}

impl AppState {
    pub(crate) fn native_transfer_error_scope(&self) -> bool {
        self.active == crate::types::Section::Tools && !self.native_tools_backup_open
            && self.native_transfer.tool == NativeTool::Transfer
            && self.desktop.supports_native_transfer()
    }

    pub(crate) fn retire_native_transfer_worker_error(&mut self) {
        self.native_transfer.worker_error_epoch = None;
    }

    pub(crate) fn finish_native_transfer_worker(&mut self, epoch: u32, result: Result<u64, String>) {
        let show_dialog = self.native_transfer_error_scope() && result.is_err();
        let transfer = &mut self.native_transfer;
        if transfer.running && transfer.epoch == epoch {
            transfer.worker_error_epoch = show_dialog.then_some(epoch);
        }
        transfer.run_completed(epoch, result);
    }


    pub(crate) fn choose_sqlite_transfer_table(
        &mut self, side: TransferSide, epoch: u32, identity: &str, choice: TransferChoice,
    ) {
        self.choose_named_sqlite_table(NativeTool::Transfer, side, epoch, identity, choice);
    }

    pub(crate) fn choose_named_sqlite_table(
        &mut self, tool: NativeTool, side: TransferSide, epoch: u32, identity: &str, choice: TransferChoice,
    ) {
        let Some((current, catalog)) = self.native_transfer.named_sqlite_catalog_lease(tool, side) else { return; };
        if current != epoch || catalog.identity != identity || catalog.choice.connection_id != choice.connection_id
            || catalog.choice == choice
            || !choice.table.as_ref().is_some_and(|name| !name.is_empty() && catalog.tables.contains(name))
        {
            return;
        }
        if tool == NativeTool::SchemaDiff {
            self.choose_transfer_catalog(side, choice, false, None, Some(identity.to_owned()));
        } else {
            self.choose_transfer_catalog(side, choice, false, Some(identity.to_owned()), None);
        }
    }

    pub(crate) fn retry_schema_catalog(&mut self, side: TransferSide, lease: u32, choice: TransferChoice, file: String) {
        if self.native_transfer.schema_catalog_retry_owner(side).as_ref() != Some(&(lease, choice.clone(), file.clone())) {
            return;
        }
        self.choose_transfer_catalog(side, choice, false, None, Some(file));
    }

    pub(crate) fn choose_transfer(&mut self, side: TransferSide, choice: TransferChoice) {
        let allow_sql = self.native_transfer.tool == NativeTool::Transfer;
        self.choose_transfer_catalog(side, choice, allow_sql, None, None);
    }

    fn choose_transfer_catalog(&mut self, side: TransferSide, choice: TransferChoice, allow_sql: bool, expected_identity: Option<String>, schema_file: Option<String>) {
        let state = &mut self.native_transfer;
        if state.busy() {
            return;
        }
        state.pairs.clear();
        state.mapping = Default::default();
        state.error = None;
        state.inserted = None;
        state.schema_diff = None;
        state.schema_error = None;
        state.sync_preview = None;
        state.sync_error = None;
        let schema_request = state.tool == NativeTool::SchemaDiff;
        let entry = state.side_mut(side);
        let epoch = entry.epoch.wrapping_add(1);
        *entry = EndpointState {
            active: Some(choice.clone()),
            loading: true,
            epoch,
            expected_named_identity: expected_identity.clone(),
            schema_request,
            schema_file: schema_file.clone(),
            ..Default::default()
        };
        let job = if schema_request {
            AdapterJob::ReadSqliteSchemaCatalog { epoch, side, choice, expected_file: schema_file }
        } else if let Some(expected_identity) = expected_identity {
            AdapterJob::ReadNamedSqliteTransferTable { epoch, side, choice, expected_identity }
        } else {
            AdapterJob::ReadNativeTransfer { epoch, side, choice, allow_sql }
        };
        if !self.desktop.begin_job(job) {
            if schema_request {
                state.schema_catalog_read_completed(epoch, side, Err(SqliteSchemaCatalogFailure {
                    message: "Cannot start the catalog read. Select the connection again.".into(), retry_file: None,
                }));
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
                    && endpoint.catalog.as_ref().is_some_and(|c| c.sql_scope.is_some())
                {
                    *endpoint = EndpointState { epoch: endpoint.epoch, ..Default::default() };
                    state.pairs.clear();
                }
            }
            // An intervening transfer can change the same table pair.
            state.sync_preview = None;
            state.sync_error = None;
            state.mapping = Default::default();
            state.tool = tool;
        }
    }

    pub(crate) fn compare_native_schema(&mut self) {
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
        state.comparing_schema = true;
        if !self.desktop.begin_job(AdapterJob::CompareNativeSchema {
            epoch: state.compare_epoch,
            request,
        }) {
            state.schema_completed(
                state.compare_epoch,
                Err("Cannot start the schema comparison.".into()),
            );
        }
    }

    pub(crate) fn preview_native_sync(&mut self) {
        let state = &mut self.native_transfer;
        if state.busy() || state.source.loading || state.target.loading {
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

    pub(crate) fn start_transfer(&mut self) {
        let state = &mut self.native_transfer;
        let Some(request) = state.confirming.take() else {
            return;
        };
        state.worker_error_epoch = None;
        state.epoch = state.epoch.wrapping_add(1);
        state.running = true;
        if !self.desktop.begin_job(AdapterJob::RunNativeTransfer {
            epoch: state.epoch,
            request,
        }) {
            let epoch = state.epoch;
            self.finish_native_transfer_worker(epoch, Err("Cannot start the transfer worker.".into()));
        }
    }
}
