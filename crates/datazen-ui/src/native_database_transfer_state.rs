//! Database transfer wizard state for the detached production port.
use std::collections::{BTreeMap, HashSet};

use datazen_ui_api::{
    native_database_transfer::{
        Applied, PlanRequest, Reply, Request, Reviewed, TableMapping, TargetTypeOverride,
    },
    native_migration_profiles::{Table as ProfileTable, TransferWriteMode},
    native_transfer::{
        NativeSqlFileMode as Mode, NativeSqlFileWriteMode, TransferCatalog, TransferChoice,
        TransferEndpoint, TransferSide,
    },
    AdapterJob,
};
use rune::{TextEdit, Tx};

use crate::{
    native_database_transfer_ddl::{editor_key, DdlDrafts},
    native_transfer_state::{MigrationStep, NativeTool},
    state_def::AppState,
    views::data_transfer::{
        column_mapping_editor::ColumnMappingEditorState,
        column_mapping_row::TransferColumnMapping,
        transfer_mapping_view::{ColumnMappingTablePatch, TransferMappingStatus, TransferTableVm},
    },
};

pub(crate) struct DatabaseForm {
    pub tables: BTreeMap<String, TableDraft>,
    pub active: Option<String>,
    pub editor: ColumnMappingEditorState,
    pub target_open: bool,
    pub review: Option<Reviewed>,
    pub ddl: DdlDrafts,
    pub applied: Option<Applied>,
    pub error: Option<String>,
    pub operation_error_open: bool,
    pub reviewing: bool,
    pub running: bool,
    pub cancellation_requested: bool,
    pub reconciliation_required: bool,
    epoch: u32,
    focus: Option<(String, bool)>,
}

#[derive(Default)]
pub(crate) struct TableDraft {
    pub selection: Option<bool>,
    pub create_new: Option<bool>,
    pub target: TextEdit,
    pub columns: Option<Vec<TransferColumnMapping>>,
}

impl Default for DatabaseForm {
    fn default() -> Self {
        Self {
            tables: BTreeMap::new(),
            active: None,
            editor: ColumnMappingEditorState::new(TransferTableVm::default(), false, true),
            target_open: false,
            review: None,
            ddl: DdlDrafts::default(),
            applied: None,
            error: None,
            operation_error_open: false,
            reviewing: false,
            running: false,
            cancellation_requested: false,
            reconciliation_required: false,
            epoch: 0,
            focus: None,
        }
    }
}

impl DatabaseForm {
    pub fn busy(&self) -> bool {
        self.reviewing || self.running
    }

    pub fn discard_review(&mut self) {
        self.review = None;
        self.ddl.execute_after_review = false;
        self.ddl.rejected_source = None;
        self.applied = None;
        self.error = None;
        self.operation_error_open = false;
        self.focus = None;
    }

    pub fn target_for(&self, name: &str, target: &TransferCatalog, mode: Mode) -> (String, bool) {
        let row = self.tables.get(name);
        let matching = mode != Mode::Structure && target.tables.iter().any(|table| table == name);
        let create = row
            .and_then(|row| row.create_new)
            .unwrap_or(mode == Mode::Structure || (mode == Mode::StructureAndData && !matching));
        let target_name = row
            .map(|row| row.target.text.trim().to_string())
            .unwrap_or_else(|| {
                if matching {
                    name.to_owned()
                } else {
                    String::new()
                }
            });
        (target_name, create)
    }

    pub fn enabled(&self, name: &str, target: &TransferCatalog, mode: Mode) -> bool {
        self.tables
            .get(name)
            .and_then(|table| table.selection)
            .unwrap_or_else(|| {
                mode != Mode::Structure && target.tables.iter().any(|table| table == name)
            })
    }

    fn edit(&mut self, name: &str, target: &TransferCatalog, mode: Mode) -> &mut TableDraft {
        let (name_value, create_new) = self.target_for(name, target, mode);
        self.tables
            .entry(name.to_owned())
            .or_insert_with(|| TableDraft {
                target: TextEdit::new(name_value),
                create_new: Some(create_new),
                ..TableDraft::default()
            })
    }

    pub fn toggle(&mut self, name: &str, target: &TransferCatalog, mode: Mode) {
        let value = !self.enabled(name, target, mode);
        self.edit(name, target, mode).selection = Some(value);
    }

    pub fn set_selected(
        &mut self,
        names: &[String],
        target: &TransferCatalog,
        mode: Mode,
        selected: bool,
    ) {
        for name in names {
            self.edit(name, target, mode).selection = Some(selected);
        }
    }

    pub fn profile_tables(
        &self,
        source: &TransferCatalog,
        target: &TransferCatalog,
        mode: Mode,
    ) -> Vec<ProfileTable> {
        source
            .tables
            .iter()
            .filter_map(|name| {
                let (target_table, create_new) = self.target_for(name, target, mode);
                if target_table.is_empty() {
                    return None;
                }
                let configured = self.tables.get(name).and_then(|row| row.columns.as_ref());
                let (columns, target_type_overrides) = configured.map_or_else(
                    || (Vec::new(), Vec::new()),
                    |columns| (active_columns(columns), explicit_target_types(columns)),
                );
                Some(ProfileTable {
                    source_table: name.clone(),
                    ddl_override: self
                        .ddl
                        .override_for(name, &target_table)
                        .map(str::to_owned),
                    target_table,
                    enabled: self.enabled(name, target, mode),
                    create_new,
                    columns,
                    target_type_overrides,
                    source_selection: Default::default(),
                })
            })
            .collect()
    }

    pub fn load_profile(
        &mut self,
        source: &TransferCatalog,
        target: &TransferCatalog,
        tables: &[ProfileTable],
    ) -> bool {
        let mut seen = HashSet::new();
        if tables.iter().any(|table| {
            !source.tables.contains(&table.source_table)
                || !seen.insert(&table.source_table)
                || (table.enabled
                    && (table.create_new == target.tables.contains(&table.target_table)))
        }) {
            return false;
        }
        *self = Self::default();
        if tables.is_empty() {
            return true;
        }
        for table in tables {
            if let Some(ddl) = &table.ddl_override {
                self.ddl.load(&table.source_table, &table.target_table, ddl);
            }
        }
        self.tables.extend(source.tables.iter().map(|name| {
            (
                name.clone(),
                TableDraft {
                    selection: Some(false),
                    ..Default::default()
                },
            )
        }));
        self.tables.extend(tables.iter().map(|table| {
            let columns = (!table.columns.is_empty()).then(|| {
                table
                    .columns
                    .iter()
                    .map(|(from, to)| TransferColumnMapping {
                        source_column: from.clone(),
                        target_column: to.clone(),
                        target_native_type: table
                            .target_type_overrides
                            .iter()
                            .find(|entry| &entry.source_column == from)
                            .map(|entry| entry.native_type.clone()),
                        ..Default::default()
                    })
                    .collect()
            });
            (
                table.source_table.clone(),
                TableDraft {
                    selection: Some(table.enabled),
                    create_new: Some(table.create_new),
                    target: TextEdit::new(&table.target_table),
                    columns,
                },
            )
        }));
        true
    }

    pub fn selected<'a>(
        &'a self,
        source: &'a TransferCatalog,
        target: &'a TransferCatalog,
        mode: Mode,
    ) -> impl Iterator<Item = &'a String> {
        source
            .tables
            .iter()
            .filter(move |name| self.enabled(name, target, mode))
    }
}

fn active_columns(columns: &[TransferColumnMapping]) -> Vec<(String, String)> {
    columns
        .iter()
        .filter(|column| !column.skip)
        .map(|column| (column.source_column.clone(), column.target_column.clone()))
        .collect()
}

fn explicit_target_types(columns: &[TransferColumnMapping]) -> Vec<TargetTypeOverride> {
    columns
        .iter()
        .filter(|column| !column.skip)
        .filter_map(|column| {
            Some(TargetTypeOverride {
                source_column: column.source_column.clone(),
                native_type: column.target_native_type.clone()?,
            })
        })
        .collect()
}

fn endpoint(catalog: &TransferCatalog) -> TransferEndpoint {
    TransferEndpoint {
        explicit_scope: catalog.choice.requested_scope.is_some(),
        connection_id: catalog.choice.connection_id.clone(),
        table: catalog.choice.table.clone().unwrap_or_default(),
        identity: catalog.identity.clone(),
        sql_scope: catalog.sql_scope.clone(),
    }
}

impl AppState {
    pub(crate) fn using_database_transfer(&self) -> bool {
        self.native_transfer.tool == NativeTool::Transfer
            && !self.native_transfer.sql_file.active
            && self.desktop.supports_native_database_transfer()
    }

    pub(crate) fn database_transfer_request(&self) -> Result<PlanRequest, String> {
        let state = &self.native_transfer;
        let draft = &state.database_transfer;
        if draft.reconciliation_required {
            return Err(crate::i18n::t("migration.verdict.rereviewBlocked").to_owned());
        }
        let options = &state.profiles.transfer_options;
        let (Some(source), Some(target)) = (&state.source.catalog, &state.target.catalog) else {
            return Err("Reread the source and target catalogs.".into());
        };
        if target.read_only {
            return Err("The target is read-only.".into());
        }
        let mut targets = HashSet::new();
        let mut tables = Vec::new();
        for name in draft.selected(source, target, options.mode) {
            let (target_name, create_new) = draft.target_for(name, target, options.mode);
            if target_name.is_empty()
                || !targets.insert(target_name.clone())
                || (!create_new && !target.tables.contains(&target_name))
            {
                return Err("Choose a distinct valid target for every selected table.".into());
            }
            let configured = draft.tables.get(name).and_then(|row| row.columns.as_ref());
            let columns = configured.map(|columns| active_columns(columns));
            let target_type_overrides =
                configured.map_or_else(Vec::new, |columns| explicit_target_types(columns));
            if columns.as_ref().is_some_and(|columns| {
                columns.is_empty() || columns.iter().any(|(_, to)| to.trim().is_empty())
            }) {
                return Err("Choose at least one valid column mapping for each table.".into());
            }
            let ddl_override = (options.write_mode == TransferWriteMode::DropCreateInsert
                || (create_new && options.mode != Mode::Data))
                .then(|| draft.ddl.override_for(name, &target_name))
                .flatten()
                .map(str::to_owned);
            tables.push(TableMapping {
                source_table: name.clone(),
                ddl_override,
                target_table: target_name,
                create_new,
                columns,
                target_type_overrides,
                source_selection: if options.mode == Mode::Structure {
                    Default::default()
                } else {
                    state.source_selection(name)?
                },
            });
        }
        if tables.is_empty() {
            return Err("Select at least one table.".into());
        }
        let write_mode = match options.write_mode {
            TransferWriteMode::Insert => NativeSqlFileWriteMode::Insert,
            TransferWriteMode::TruncateInsert => NativeSqlFileWriteMode::TruncateInsert,
            TransferWriteMode::DropCreateInsert => NativeSqlFileWriteMode::DropCreateInsert,
        };
        Ok(PlanRequest {
            source: endpoint(source),
            target: endpoint(target),
            tables,
            mode: options.mode,
            write_mode,
            batch_size: state
                .sql_file
                .valid_batch_size()
                .ok_or("Choose a valid batch size.")?,
            stop_on_error: options.stop_on_error,
            use_target_default_collation: options.use_target_default_collation,
        })
    }

    pub(crate) fn select_database_mapping(&mut self, name: &str) {
        let draft = &mut self.native_transfer;
        if draft.busy() || draft.source.loading || draft.target.loading {
            return;
        }
        let (Some(source), Some(target)) = (&draft.source.catalog, &draft.target.catalog) else {
            return;
        };
        let mode = draft.profiles.transfer_options.mode;
        draft.database_transfer.active = Some(name.to_owned());
        draft.database_transfer.edit(name, target, mode);
        let (target_name, new_target) = draft.database_transfer.target_for(name, target, mode);
        let source_choice =
            (source.choice.table.as_deref() != Some(name)).then(|| TransferChoice {
                table: Some(name.to_owned()),
                ..source.choice.clone()
            });
        let target_choice = (!new_target
            && target.tables.contains(&target_name)
            && target.choice.table.as_ref() != Some(&target_name))
        .then(|| TransferChoice {
            table: Some(target_name),
            ..target.choice.clone()
        });
        if let Some(choice) = source_choice {
            self.choose_transfer(TransferSide::Source, choice);
        }
        if let Some(choice) = target_choice {
            self.choose_transfer(TransferSide::Target, choice);
        }
        self.refresh_database_mapping();
    }

    pub(crate) fn pick_database_mapping(&mut self, table: &str, by_keys: bool) {
        if self.native_transfer.database_transfer.active.as_deref() == Some(table) {
            return;
        }
        self.select_database_mapping(table);
        self.native_transfer.database_transfer.focus =
            Some((format!("data-transfer-mapping-table-item-{table}"), by_keys));
    }

    pub(crate) fn set_database_target(
        &mut self,
        target_name: &str,
        create_new: bool,
        by_keys: bool,
    ) {
        let state = &mut self.native_transfer;
        let form = &mut state.database_transfer;
        let Some(active) = form.active.clone() else {
            return;
        };
        let Some(target) = &state.target.catalog else {
            return;
        };
        let row = form.edit(&active, target, state.profiles.transfer_options.mode);
        row.create_new = Some(create_new);
        row.target.replace_text(target_name.to_owned());
        row.columns = None;
        form.target_open = false;
        form.focus = Some((
            if create_new {
                "data-transfer-new-target-table"
            } else {
                "data-transfer-target-table-trigger"
            }
            .to_owned(),
            by_keys,
        ));
        self.select_database_mapping(&active);
    }

    pub(crate) fn refresh_database_mapping(&mut self) {
        if !self.using_database_transfer() {
            return;
        }
        let state = &mut self.native_transfer;
        let form = &mut state.database_transfer;
        let (Some(source), Some(target), Some(active)) = (
            &state.source.catalog,
            &state.target.catalog,
            form.active.as_deref(),
        ) else {
            return;
        };
        if source.choice.table.as_deref() != Some(active) {
            return;
        }
        let (target_name, create_new) =
            form.target_for(active, target, state.profiles.transfer_options.mode);
        let derives_columns = create_new
            || state.profiles.transfer_options.write_mode == TransferWriteMode::DropCreateInsert;
        let columns = if derives_columns {
            source.columns.clone()
        } else if target.choice.table.as_ref() == Some(&target_name) {
            target.columns.clone()
        } else {
            Vec::new()
        };
        let mappings = form
            .tables
            .get(active)
            .and_then(|row| row.columns.clone())
            .unwrap_or_else(|| {
                source
                    .columns
                    .iter()
                    .map(|column| TransferColumnMapping {
                        source_column: column.clone(),
                        target_column: if columns.contains(column) {
                            column.clone()
                        } else {
                            String::new()
                        },
                        skip: !columns.contains(column),
                        ..Default::default()
                    })
                    .collect()
            });
        form.editor = ColumnMappingEditorState::new(
            TransferTableVm {
                source_table: active.to_owned(),
                target_table: target_name,
                status: if create_new {
                    TransferMappingStatus::CreateNew
                } else {
                    TransferMappingStatus::Matched
                },
                create_new,
                enabled: true,
                column_mappings: mappings,
                source_columns: Some(source.columns.clone()),
                source_column_types: source
                    .column_types
                    .iter()
                    .map(|metadata| (metadata.column.clone(), metadata.source_native_type.clone()))
                    .collect(),
                target_columns: Some(columns),
                ..Default::default()
            },
            state.profiles.transfer_options.mode != Mode::Data,
            target.read_only,
        );
        let target_engine = target
            .sql_scope
            .as_ref()
            .map_or("sqlite", |scope| scope.engine.as_str());
        form.editor.target_type_suggestions = source
            .column_types
            .iter()
            .filter_map(|metadata| {
                Some((
                    metadata.column.clone(),
                    metadata.suggested_targets.get(target_engine)?.clone(),
                ))
            })
            .collect();
    }

    pub(crate) fn change_database_columns(&mut self, patch: ColumnMappingTablePatch) {
        let form = &mut self.native_transfer.database_transfer;
        let Some(active) = form.active.as_ref() else {
            return;
        };
        let Some(row) = form.tables.get_mut(active) else {
            return;
        };
        if let Some(columns) = patch.column_mappings.as_ref() {
            if row.columns.as_ref() != Some(columns) {
                form.ddl.discard(active);
            }
            row.columns = Some(columns.clone());
            form.editor.apply_table_patch(&patch);
        }
    }

    pub(crate) fn review_database_transfer(&mut self, tx: &mut Tx) {
        if !self.using_database_transfer() || self.native_transfer.busy() {
            return;
        }
        match self.database_transfer_request() {
            Ok(mut request) => {
                // Show the generated preview first, including when a loaded profile
                // contains an edit that needs correcting before execution.
                for table in &mut request.tables {
                    table.ddl_override = None;
                }
                self.submit_database_transfer(Request::Review(request), tx);
            }
            Err(error) => self.native_transfer.database_transfer.error = Some(error),
        }
    }

    pub(crate) fn database_ddl_changed(&mut self, source: &str) {
        let form = &mut self.native_transfer.database_transfer;
        form.ddl.dirty = true;
        form.ddl.last_edited = Some(source.to_owned());
        form.ddl.rejected_source = None;
        form.error = None;
        self.desktop.discard_native_transfer_confirmation();
    }

    pub(crate) fn execute_database_transfer(&mut self, tx: &mut Tx) {
        if self.native_transfer.busy() || self.native_transfer.database_transfer.review.is_none() {
            return;
        }
        if self.native_transfer.database_transfer.ddl.dirty {
            match self.database_transfer_request() {
                Ok(request) => {
                    self.native_transfer
                        .database_transfer
                        .ddl
                        .execute_after_review = true;
                    self.submit_database_transfer(Request::Review(request), tx);
                }
                Err(error) => self.native_transfer.database_transfer.error = Some(error),
            }
        } else {
            self.confirm_or_run_database_transfer(tx);
        }
    }

    fn confirm_or_run_database_transfer(&mut self, tx: &mut Tx) {
        if self
            .native_transfer
            .database_transfer
            .review
            .as_ref()
            .is_some_and(|review| review.destructive)
        {
            self.native_transfer.confirm_open = true;
        } else {
            self.run_database_transfer(tx);
        }
    }

    pub(crate) fn run_database_transfer(&mut self, tx: &mut Tx) {
        if self.native_transfer.database_transfer.ddl.dirty {
            return;
        }
        let Some(plan) = self.native_transfer.database_transfer.review.take() else {
            return;
        };
        self.submit_database_transfer(
            Request::Execute {
                token: plan.token,
                confirm_destructive: plan.destructive,
            },
            tx,
        );
    }

    pub(crate) fn cancel_database_transfer(&mut self) {
        if self.desktop.cancel_native_database_transfer() {
            self.native_transfer
                .database_transfer
                .cancellation_requested = true;
        }
    }

    fn submit_database_transfer(&mut self, request: Request, tx: &mut Tx) {
        let form = &mut self.native_transfer.database_transfer;
        form.error = None;
        form.operation_error_open = false;
        form.ddl.rejected_source = None;
        form.applied = None;
        form.cancellation_requested = false;
        form.epoch = form.epoch.wrapping_add(1);
        form.reviewing = matches!(request, Request::Review(_));
        form.running = !form.reviewing;
        if form.running {
            self.native_transfer.step = MigrationStep::Result;
        }
        let epoch = form.epoch;
        if !self
            .desktop
            .begin_job(AdapterJob::NativeDatabaseTransfer { epoch, request })
        {
            self.finish_database_transfer(
                epoch,
                Err("Cannot start the database transfer worker.".into()),
            );
        }
        tx.wake_after(std::time::Duration::from_millis(15));
    }

    pub(crate) fn finish_database_transfer(&mut self, epoch: u32, result: Result<Reply, String>) {
        let form = &mut self.native_transfer.database_transfer;
        if form.epoch != epoch || !form.busy() {
            return;
        }
        let reviewed = form.reviewing;
        form.reviewing = false;
        form.running = false;
        form.cancellation_requested = false;
        match result {
            Ok(Reply::Reviewed(review)) if reviewed => {
                if form.ddl.execute_after_review {
                    form.ddl.dirty = false;
                    if form
                        .review
                        .as_ref()
                        .is_none_or(|previous| previous.generated_scope != review.generated_scope)
                    {
                        form.ddl.execute_after_review = false;
                        form.error = Some(crate::i18n::t("transfer.previewScopeChanged").into());
                    }
                } else {
                    form.ddl.seed(&review);
                }
                form.review = Some(review);
                form.focus = Some(("data-transfer-execute".into(), true));
            }
            Ok(Reply::Applied(result)) if !reviewed => {
                form.reconciliation_required = result.tables.iter().any(|table| {
                    table.outcome == datazen_ui_api::native_database_transfer::Outcome::Unknown
                });
                form.applied = Some(result);
                let focus = if form.reconciliation_required {
                    "data-transfer-reconcile-required"
                } else {
                    "data-transfer-next"
                };
                form.focus = Some((focus.into(), true));
            }
            Err(error) => {
                let key = if std::mem::take(&mut form.ddl.execute_after_review) {
                    form.ddl.rejected_source = form.review.as_ref().and_then(|review| {
                        review.statements.iter().find_map(|statement| {
                            let heading = format!("{}: ", statement.source);
                            error
                                .starts_with(&heading)
                                .then(|| statement.source.clone())
                        })
                    });
                    form.ddl
                        .rejected_source
                        .as_deref()
                        .or(form.ddl.last_edited.as_deref())
                        .map_or_else(|| "data-transfer-execute".to_owned(), editor_key)
                } else {
                    "data-transfer-back".to_owned()
                };
                form.error = Some(error);
                if form.ddl.rejected_source.is_some() {
                    form.focus = Some((key, true));
                } else {
                    form.operation_error_open = true;
                }
            }
            _ => {}
        }
    }

    pub(crate) fn restore_database_transfer_focus(&mut self, tx: &mut Tx) {
        let state = &mut self.native_transfer;
        let form = &mut state.database_transfer;
        if !form.reviewing && std::mem::take(&mut form.ddl.execute_after_review) {
            self.confirm_or_run_database_transfer(tx);
            return;
        }
        if !state.source.loading && !state.target.loading {
            if let Some((key, by_keys)) = state.database_transfer.focus.take() {
                tx.focus(key, by_keys);
            }
        }
    }
}
