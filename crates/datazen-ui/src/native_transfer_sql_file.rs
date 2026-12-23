use std::collections::{BTreeMap, BTreeSet};

use datazen_ui_api::{
    native_transfer::{
        NativeSqlFileCompression, NativeSqlFileDestination, NativeSqlFileEncoding,
        NativeSqlFileMode, NativeSqlFileOptions, NativeSqlFileReview, NativeSqlFileTableMapping,
        NativeSqlFileTransferRequest, NativeSqlFileWriteMode, TransferEndpoint, TransferSide,
    },
    AdapterJob,
};
use rune::{FileDialogOptions, TextEdit, Tx};

use crate::{
    i18n::t,
    native_transfer_state::{MigrationStep, NativeTool},
    state_def::AppState,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SqlFileSelect {
    Dialect,
    Encoding,
    Compression,
    WriteMode,
}

pub(crate) struct SqlFileForm {
    pub active: bool,
    pub destination: Option<NativeSqlFileDestination>,
    pub dialect: Option<String>,
    pub encoding: NativeSqlFileEncoding,
    pub compression: NativeSqlFileCompression,
    pub database: TextEdit,
    pub schema: TextEdit,
    pub target_table: TextEdit,
    pub columns: BTreeMap<String, TextEdit>,
    pub skipped_columns: BTreeSet<String>,
    pub selected_tables: Option<BTreeSet<String>>,
    table_edits: BTreeMap<String, FileTableEdit>,
    loaded_columns: Option<Vec<(String, String)>>,
    pub batch_size: TextEdit,
    pub mode: NativeSqlFileMode,
    pub select: Option<SqlFileSelect>,
    pub review: Option<NativeSqlFileReview>,
    pub reviewing: bool,
    pub running: bool,
    pub finished: Option<u64>,
    pub error: Option<String>,
    pub operation_error_open: bool,
    epoch: u32,
    picking: bool,
    approved: Option<NativeSqlFileTransferRequest>,
}

#[derive(Default)]
struct FileTableEdit {
    target: TextEdit,
    columns: BTreeMap<String, TextEdit>,
    skipped: BTreeSet<String>,
    source_columns: Vec<String>,
    loaded_columns: Option<Vec<(String, String)>>,
}

impl Default for SqlFileForm {
    fn default() -> Self {
        Self {
            active: false,
            destination: None,
            dialect: None,
            encoding: NativeSqlFileEncoding::Utf8,
            compression: NativeSqlFileCompression::None,
            database: TextEdit::default(),
            schema: TextEdit::default(),
            target_table: TextEdit::default(),
            columns: BTreeMap::new(),
            skipped_columns: BTreeSet::new(),
            selected_tables: None,
            table_edits: BTreeMap::new(),
            loaded_columns: None,
            batch_size: TextEdit::new("500"),
            mode: NativeSqlFileMode::Data,
            select: None,
            review: None,
            reviewing: false,
            running: false,
            finished: None,
            error: None,
            operation_error_open: false,
            epoch: 0,
            picking: false,
            approved: None,
        }
    }
}

impl SqlFileForm {
    pub fn table_selected(&self, name: &str) -> bool {
        self.selected_tables
            .as_ref()
            .is_none_or(|selected| selected.contains(name))
    }

    pub fn toggle_table(&mut self, available: &[String], name: &str) {
        if !available.iter().any(|table| table == name) {
            return;
        }
        let selected = self
            .selected_tables
            .get_or_insert_with(|| available.iter().cloned().collect());
        if !selected.remove(name) {
            selected.insert(name.to_owned());
        }
    }

    pub fn target_for(&self, current: Option<&str>, name: &str) -> String {
        let edit = if current == Some(name) {
            Some(&self.target_table)
        } else {
            self.table_edits.get(name).map(|edit| &edit.target)
        };
        edit.and_then(optional).unwrap_or_else(|| name.to_owned())
    }

    pub fn clear_tables(&mut self) {
        self.selected_tables = None;
        self.table_edits.clear();
        self.target_table = TextEdit::default();
        self.columns.clear();
        self.skipped_columns.clear();
        self.loaded_columns = None;
    }

    fn activate_table(&mut self, previous: Option<&str>, previous_columns: &[String], name: &str) {
        let next = self.table_edits.remove(name).unwrap_or_default();
        let previous_edit = FileTableEdit {
            target: std::mem::replace(&mut self.target_table, next.target),
            columns: std::mem::replace(&mut self.columns, next.columns),
            skipped: std::mem::replace(&mut self.skipped_columns, next.skipped),
            source_columns: previous_columns.to_vec(),
            loaded_columns: std::mem::replace(&mut self.loaded_columns, next.loaded_columns),
        };
        if let Some(previous) = previous {
            self.table_edits.insert(previous.to_owned(), previous_edit);
        }
    }

    pub fn apply_loaded_columns(&mut self, columns: &[String]) {
        if let Some(mappings) = self.loaded_columns.take() {
            self.load_columns(columns, &mappings);
        }
    }

    pub fn load_tables(
        &mut self,
        source: &datazen_ui_api::native_transfer::TransferCatalog,
        tables: &[datazen_ui_api::native_migration_profiles::Table],
    ) {
        self.clear_tables();
        if tables.is_empty() {
            return;
        }
        self.selected_tables = Some(
            tables
                .iter()
                .filter(|table| table.enabled)
                .map(|table| table.source_table.clone())
                .collect(),
        );
        for table in tables {
            if source.choice.table.as_deref() == Some(&table.source_table) {
                self.target_table = TextEdit::new(&table.target_table);
                self.load_columns(&source.columns, &table.columns);
            } else {
                self.table_edits.insert(
                    table.source_table.clone(),
                    FileTableEdit {
                        target: TextEdit::new(&table.target_table),
                        loaded_columns: (!table.columns.is_empty()).then(|| table.columns.clone()),
                        ..Default::default()
                    },
                );
            }
        }
    }

    pub fn table_mappings(
        &self,
        source: &datazen_ui_api::native_transfer::TransferCatalog,
    ) -> Vec<NativeSqlFileTableMapping> {
        let active = source.choice.table.as_deref();
        source
            .tables
            .iter()
            .filter(|name| self.table_selected(name))
            .map(|name| {
                let columns = if active == Some(name) {
                    Some(self.column_pairs(&source.columns))
                } else {
                    self.table_edits.get(name).and_then(|edit| {
                        edit.loaded_columns.clone().or_else(|| {
                            (!edit.source_columns.is_empty()).then(|| {
                                mapped_columns(&edit.source_columns, &edit.columns, &edit.skipped)
                            })
                        })
                    })
                };
                NativeSqlFileTableMapping {
                    source_table: name.clone(),
                    target_table: self.target_for(active, name),
                    columns,
                    source_selection: Default::default(),
                }
            })
            .collect()
    }

    pub fn column_pairs(&self, source: &[String]) -> Vec<(String, String)> {
        mapped_columns(source, &self.columns, &self.skipped_columns)
    }

    pub fn load_columns(&mut self, source: &[String], mappings: &[(String, String)]) {
        self.skipped_columns.clear();
        self.columns = source
            .iter()
            .map(|name| {
                let target = if mappings.is_empty() {
                    name.as_str()
                } else {
                    mappings
                        .iter()
                        .find(|(from, _)| name == from)
                        .map_or("", |(_, to)| to.as_str())
                };
                (name.clone(), TextEdit::new(target))
            })
            .collect();
    }

    pub fn valid_batch_size(&self) -> Option<u32> {
        self.batch_size
            .text
            .parse::<u32>()
            .ok()
            .filter(|size| (1..=500).contains(size))
    }

    pub fn busy(&self) -> bool {
        self.reviewing || self.running || self.picking
    }

    pub fn invalidate(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.select = None;
        self.reviewing = false;
        self.picking = false;
        self.review = None;
        self.approved = None;
        self.finished = None;
        self.error = None;
        self.operation_error_open = false;
    }
}

impl AppState {
    pub(crate) fn choose_sql_file_mapping_table(&mut self, table: &str) {
        let state = &mut self.native_transfer;
        if !state.sql_file.active || state.sql_file.busy() || state.source.loading {
            return;
        }
        let Some(catalog) = &state.source.catalog else {
            return;
        };
        if !state.sql_file.table_selected(table)
            || !catalog.tables.iter().any(|name| name == table)
            || catalog.choice.table.as_deref() == Some(table)
        {
            return;
        }
        let choice = datazen_ui_api::native_transfer::TransferChoice {
            table: Some(table.to_owned()),
            ..catalog.choice.clone()
        };
        state
            .sql_file
            .activate_table(catalog.choice.table.as_deref(), &catalog.columns, table);
        self.choose_transfer(TransferSide::Source, choice);
    }

    pub(crate) fn choose_transfer_sql_file(&mut self, tx: &mut Tx) {
        let draft = &mut self.native_transfer.sql_file;
        if self.native_transfer.tool != NativeTool::Transfer
            || draft.busy()
            || !self.desktop.supports_native_transfer_sql_file()
        {
            return;
        }
        draft.invalidate();
        draft.picking = true;
        let epoch = draft.epoch;
        let file_name = match draft.compression {
            NativeSqlFileCompression::None => "transfer.sql",
            NativeSqlFileCompression::Gzip => "transfer.sql.gz",
        };
        tx.save_file(
            FileDialogOptions {
                title: t("transfer.destination.sqlFile").to_owned(),
                file_name: Some(file_name.to_owned()),
                ..Default::default()
            }
            .filter("SQL", &["sql", "gz"]),
            move |state: &mut Self, result, tx| {
                let draft = &mut state.native_transfer.sql_file;
                if state.native_transfer.tool != NativeTool::Transfer
                    || draft.epoch != epoch
                    || !draft.picking
                {
                    return;
                }
                draft.picking = false;
                match result {
                    Ok(Some(path)) => match state.desktop.register_native_transfer_sql_file(path) {
                        Ok(destination) => {
                            draft.destination = Some(destination);
                            draft.active = true;
                            state.native_transfer.step = MigrationStep::Endpoints;
                            state.native_transfer.endpoint_picker = None;
                        }
                        Err(error) => draft.error = Some(error),
                    },
                    Ok(None) => {}
                    Err(_) => {
                        draft.error = Some(t("transfer.destination.filePickerFailed").to_owned())
                    }
                }
                tx.focus("data-transfer-destination-sql-file", true);
            },
        );
    }

    pub(crate) fn select_transfer_database(&mut self, tx: &mut Tx) {
        if self.native_transfer.sql_file.busy() {
            return;
        }
        self.native_transfer.sql_file.invalidate();
        self.native_transfer.sql_file.active = false;
        self.native_transfer.sql_file.mode = NativeSqlFileMode::Data;
        let options = &mut self.native_transfer.profiles.transfer_options;
        options.mode = NativeSqlFileMode::Data;
        options.write_mode = datazen_ui_api::native_migration_profiles::TransferWriteMode::Insert;
        options.confirmed_destructive = false;
        self.desktop.discard_native_transfer_sql_file_review();
        tx.focus("data-transfer-destination-database", true);
    }

    pub(crate) fn review_transfer_sql_file(&mut self) {
        let state = &mut self.native_transfer;
        let source_selections = &state.source_selections;
        let form = &mut state.sql_file;
        if state.tool != NativeTool::Transfer || !form.active || form.busy() {
            return;
        }
        let Some(source) = state.source.catalog.as_ref() else {
            return;
        };
        let (Some(table), Some(destination)) = (&source.choice.table, &form.destination) else {
            return;
        };
        let mut tables = form.table_mappings(source);
        for table in &mut tables {
            if let Some(draft) = source_selections.get(&table.source_table) {
                match draft.request() {
                    Ok(selection) => table.source_selection = selection,
                    Err(message) => {
                        form.error = Some(message.into());
                        return;
                    }
                }
            }
        }
        let options = &state.profiles.transfer_options;
        let Some(batch_size) = form.valid_batch_size() else {
            form.error = Some(t("transfer.batchSizeLimit").into());
            return;
        };
        let request = NativeSqlFileTransferRequest {
            source: TransferEndpoint {
                explicit_scope: false,
                connection_id: source.choice.connection_id.clone(),
                table: table.clone(),
                identity: source.identity.clone(),
                sql_scope: source.sql_scope.clone(),
            },
            destination: destination.clone(),
            dialect: form.dialect.clone(),
            encoding: form.encoding,
            compression: form.compression,
            database: optional(&form.database),
            schema: optional(&form.schema),
            tables,
            mode: form.mode,
            options: NativeSqlFileOptions {
                batch_size,
                stop_on_error: options.stop_on_error,
                write_mode: match options.write_mode {
                    datazen_ui_api::native_migration_profiles::TransferWriteMode::Insert => NativeSqlFileWriteMode::Insert,
                    datazen_ui_api::native_migration_profiles::TransferWriteMode::TruncateInsert => NativeSqlFileWriteMode::TruncateInsert,
                    datazen_ui_api::native_migration_profiles::TransferWriteMode::DropCreateInsert => NativeSqlFileWriteMode::DropCreateInsert,
                },
                confirmed_destructive: options.confirmed_destructive,
                use_target_default_collation: options.use_target_default_collation,
            },
            reviewed_schema: None,
        };
        self.desktop.discard_native_transfer_sql_file_review();
        form.invalidate();
        form.reviewing = self
            .desktop
            .begin_job(AdapterJob::ReviewNativeTransferSqlFile {
                epoch: form.epoch,
                request: request.clone(),
            });
        state.step = MigrationStep::Preview;
        if form.reviewing {
            form.approved = Some(request);
        } else {
            form.error = Some("Could not start SQL file review.".into());
            form.operation_error_open = true;
        }
    }

    pub(crate) fn finish_transfer_sql_file_review(
        &mut self,
        epoch: u32,
        result: Result<NativeSqlFileReview, String>,
    ) {
        let form = &mut self.native_transfer.sql_file;
        if form.epoch != epoch || !form.active || !form.reviewing {
            return;
        }
        form.reviewing = false;
        match (result, &mut form.approved) {
            (Ok(review), Some(request)) => {
                request.reviewed_schema = Some(review.fingerprint.clone());
                form.review = Some(review);
            }
            (Err(error), _) => {
                form.approved = None;
                form.error = Some(error);
                form.operation_error_open = true;
            }
            _ => {}
        }
    }

    pub(crate) fn run_transfer_sql_file(&mut self) {
        let form = &mut self.native_transfer.sql_file;
        if !form.active || form.busy() || form.review.is_none() {
            return;
        }
        let Some(request) = form.approved.take() else {
            return;
        };
        form.epoch = form.epoch.wrapping_add(1);
        form.running = self
            .desktop
            .begin_job(AdapterJob::RunNativeTransferSqlFile {
                epoch: form.epoch,
                request,
            });
        form.review = None;
        self.native_transfer.step = MigrationStep::Result;
        if !form.running {
            form.error = Some(
                "Could not start SQL file transfer. Review the current file target again.".into(),
            );
            form.operation_error_open = true;
        }
    }

    pub(crate) fn finish_transfer_sql_file(&mut self, epoch: u32, result: Result<u64, String>) {
        let form = &mut self.native_transfer.sql_file;
        if !form.active || !form.running || form.epoch != epoch {
            return;
        }
        form.running = false;
        match result {
            Ok(rows) => form.finished = Some(rows),
            Err(error) => {
                form.error = Some(error);
                form.operation_error_open = true;
            }
        }
    }

    pub(crate) fn choose_sql_file_source(&mut self, id: String) {
        let state = &mut self.native_transfer;
        if state.sql_file.busy()
            || state
                .source
                .catalog
                .as_ref()
                .is_some_and(|catalog| catalog.choice.connection_id == id)
        {
            return;
        }
        state.sql_file.invalidate();
        state.sql_file.clear_tables();
        self.desktop.discard_native_transfer_sql_file_review();
        self.choose_migration_connection(TransferSide::Source, id);
    }
}

fn mapped_columns(
    source: &[String],
    edits: &BTreeMap<String, TextEdit>,
    skipped: &BTreeSet<String>,
) -> Vec<(String, String)> {
    source
        .iter()
        .filter(|name| !skipped.contains(*name))
        .filter_map(|name| match edits.get(name) {
            Some(edit) => optional(edit).map(|target| (name.clone(), target)),
            None => Some((name.clone(), name.clone())),
        })
        .collect()
}

fn optional(value: &TextEdit) -> Option<String> {
    let value = value.text.trim();
    (!value.is_empty()).then(|| value.to_owned())
}
