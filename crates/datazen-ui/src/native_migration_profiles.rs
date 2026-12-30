use datazen_ui_api::{
    native_migration_profiles::{
        Draft, Endpoint, Error, Kind, Options, Reply, Request, Revision, SchemaOptions, Summary,
        SyncOptions, Table, TransferDestination, TransferOptions,
    },
    native_transfer::{NativeSqlScope, TransferCatalog, TransferChoice, TransferSide},
    AdapterJob,
};
use rune::{TextEdit, Tx};

use crate::{
    native_transfer_state::{MigrationStep, NativeTool},
    state_def::AppState,
};

#[derive(Default)]
pub(crate) struct ProfileForm {
    pub name: TextEdit,
    pub rows: Vec<Summary>,
    pub selected: Option<Revision>,
    pub picker: bool,
    pub focus_action: Option<&'static str>,
    pub error: Option<String>,
    pub status: Option<&'static str>,
    pub sync_options: SyncOptions,
    pub schema_options: SchemaOptions,
    pub transfer_options: TransferOptions,
    pub sending: bool,
    epoch: u64,
    restoring: Option<Draft>,
}

impl ProfileForm {
    pub(crate) fn busy(&self) -> bool {
        self.sending || self.restoring.is_some()
    }
}

impl NativeTool {
    pub(crate) fn profile_kind(self) -> Option<Kind> {
        match self {
            Self::Transfer => Some(Kind::Transfer),
            Self::SyncPreview => Some(Kind::Sync),
            Self::SchemaDiff => Some(Kind::Schema),
        }
    }
}

impl AppState {
    pub(crate) fn list_migration_profiles(&mut self) {
        self.request_migration_profile(Request::List);
    }

    pub(crate) fn load_migration_profile(&mut self) {
        if let Some(revision) = self.native_transfer.profiles.selected.clone() {
            self.request_migration_profile(Request::Load(revision));
        }
    }

    pub(crate) fn save_migration_profile(&mut self) {
        let tool = self.native_transfer.tool;
        if self.native_transfer.profiles.busy() {
            return;
        }
        let Some(draft) = self.migration_profile_draft(tool) else {
            self.native_transfer.profiles.focus_action = control_key(tool, "save");
            self.native_transfer.profiles.error = Some(Error::Invalid.message().into());
            return;
        };
        let expected = self.native_transfer.profiles.selected.clone();
        self.request_migration_profile(Request::Save { expected, draft });
    }

    pub(crate) fn delete_migration_profile(&mut self, tx: &mut Tx) {
        let tool = self.native_transfer.tool;
        if let Some(key) = control_key(tool, "delete") {
            tx.focus(key, true);
        }
        if tool != NativeTool::Transfer {
            if let Some(revision) = self.native_transfer.profiles.selected.clone() {
                self.request_migration_profile(Request::Delete(revision));
            }
        }
    }

    fn migration_profile_draft(&self, tool: NativeTool) -> Option<Draft> {
        let state = &self.native_transfer;
        let name = state.profiles.name.text.trim();
        if name.is_empty() || state.source.loading || state.target.loading {
            return None;
        }
        let source = state.source.catalog.as_ref()?;
        let file_mode = tool == NativeTool::Transfer && state.sql_file.active;
        let target = if file_mode {
            None
        } else {
            Some(state.target.catalog.as_ref()?)
        };
        let endpoint = |catalog: &TransferCatalog| Endpoint {
            connection_id: catalog.choice.connection_id.clone(),
            database: Some(
                catalog
                    .sql_scope
                    .as_ref()
                    .map_or("main", |scope| &scope.database)
                    .into(),
            ),
            schema: catalog
                .sql_scope
                .as_ref()
                .and_then(|scope| scope.schema.clone()),
        };
        let optional =
            |text: &TextEdit| (!text.text.trim().is_empty()).then(|| text.text.trim().to_owned());
        let options = match tool {
            NativeTool::Transfer => {
                let mut options = state.profiles.transfer_options.clone();
                options.batch_size = state.sql_file.valid_batch_size()?;
                if file_mode {
                    options.mode = state.sql_file.mode;
                    options.destination = TransferDestination::SqlFile {
                        dialect: state.sql_file.dialect.clone(),
                        encoding: state.sql_file.encoding,
                        compression: state.sql_file.compression,
                        database: optional(&state.sql_file.database),
                        schema: optional(&state.sql_file.schema),
                    };
                } else {
                    options.destination = TransferDestination::Database;
                }
                Options::Transfer(options)
            }
            NativeTool::SyncPreview => Options::Sync(state.profiles.sync_options.clone()),
            NativeTool::SchemaDiff => {
                let mut options = state.profiles.schema_options.clone();
                (options.source_objects, options.target_objects) = state.schema_objects.selected();
                options.target_only_tables = state.schema_table_config_names().1;
                Options::Schema(options)
            }
        };
        let table = source
            .choice
            .table
            .as_ref()
            .zip(target.and_then(|c| c.choice.table.clone()))
            .map(|(source_table, target)| Table {
                source_table: source_table.clone(),
                target_table: target,
                enabled: true,
                create_new: false,
                target_type_overrides: Vec::new(),
                ddl_override: None,
                columns: state.pairs.clone(),
                source_selection: Default::default(),
            });
        let mut tables = if file_mode {
            let mappings = state.sql_file.table_mappings(source);
            if mappings
                .iter()
                .any(|mapping| mapping.columns.as_ref().is_some_and(Vec::is_empty))
            {
                return None;
            }
            mappings
                .into_iter()
                .map(|mapping| Table {
                    source_table: mapping.source_table,
                    target_table: mapping.target_table,
                    enabled: true,
                    create_new: false,
                    target_type_overrides: Vec::new(),
                    ddl_override: None,
                    columns: mapping.columns.unwrap_or_default(),
                    source_selection: Default::default(),
                })
                .collect()
        } else if self.using_database_transfer() {
            state.database_transfer.profile_tables(
                source,
                target?,
                state.profiles.transfer_options.mode,
            )
        } else if tool == NativeTool::SyncPreview {
            crate::views::native_transfer::sync_tables_for_profile(self)?
        } else if tool == NativeTool::SchemaDiff {
            state
                .schema_table_config_names()
                .0
                .into_iter()
                .map(|name| Table {
                    source_table: name.clone(),
                    target_table: name,
                    enabled: true,
                    create_new: false,
                    target_type_overrides: Vec::new(),
                    ddl_override: None,
                    columns: Vec::new(),
                    source_selection: Default::default(),
                })
                .collect()
        } else {
            table.into_iter().collect()
        };
        if tool == NativeTool::Transfer {
            for table in &mut tables {
                table.source_selection = state.source_selection(&table.source_table).ok()?;
            }
        }
        Some(Draft {
            name: name.to_owned(),
            source: endpoint(source),
            target: target.map(endpoint),
            tables,
            options,
        })
    }

    fn request_migration_profile(&mut self, request: Request) {
        let state = &mut self.native_transfer;
        let Some(kind) = state.tool.profile_kind() else {
            return;
        };
        if state.profiles.busy()
            || state.busy()
            || state.sql_file.busy()
            || !self.desktop.supports_native_migration_profiles(kind)
        {
            return;
        }
        let form = &mut state.profiles;
        form.focus_action = match &request {
            Request::List => None,
            Request::Load(_) => control_key(state.tool, "load"),
            Request::Save { .. } => control_key(state.tool, "save"),
            Request::Delete(_) => control_key(state.tool, "delete"),
        };
        form.picker = false;
        form.error = None;
        form.status = None;
        form.epoch = form.epoch.wrapping_add(1);
        form.sending = self.desktop.begin_job(AdapterJob::NativeMigrationProfiles {
            epoch: form.epoch,
            kind,
            request,
        });
        if !form.sending {
            form.error = Some(Error::Unavailable.message().into());
        }
    }

    pub(crate) fn migration_profile_reply(
        &mut self,
        epoch: u64,
        kind: Kind,
        result: Result<Reply, Error>,
    ) {
        let state = &mut self.native_transfer;
        let form = &mut state.profiles;
        if state.tool.profile_kind() != Some(kind) || epoch != form.epoch || !form.sending {
            return;
        }
        form.sending = false;
        match result {
            Ok(Reply::List(rows)) => form.rows = rows,
            Ok(Reply::Saved { profile, list }) => {
                form.name = TextEdit::new(profile.name);
                form.selected = Some(profile.revision);
                form.rows = list;
                form.status = Some("profile.saved");
                if kind == Kind::Schema && state.schema_deployment.saving_profile {
                    state.schema_deployment.saving_profile = false;
                    form.name = TextEdit::default();
                    form.focus_action = control_key(state.tool, "save");
                }
            }
            Ok(Reply::Deleted(rows)) => {
                form.selected = None;
                form.name = TextEdit::default();
                form.rows = rows;
                form.status = Some("profile.deleted");
            }
            Ok(Reply::Loaded { profile, mut draft }) => {
                let file_profile = matches!(&draft.options, Options::Transfer(options)
                    if matches!(options.destination, TransferDestination::SqlFile { .. }));
                let database_profile = kind == Kind::Transfer
                    && !file_profile
                    && self.desktop.supports_native_database_transfer();
                if kind != Kind::Sync && !database_profile {
                    draft.tables.retain(|table| table.enabled);
                }
                if kind == Kind::Transfer
                    && !file_profile
                    && !database_profile
                    && draft.tables.len() > 1
                {
                    form.error = Some(Error::UnsupportedScope.message().into());
                    return;
                }
                form.selected = Some(profile.revision);
                let table = (kind != Kind::Schema)
                    .then(|| draft.tables.iter().find(|table| table.enabled))
                    .flatten();
                let engines = self.desktop.native_migration_engines();
                let selected_scope = |endpoint: &Endpoint| {
                    let database = endpoint.database.as_ref()?;
                    self.desktop_connections
                        .as_ref()?
                        .iter()
                        .find(|profile| {
                            profile.id == endpoint.connection_id
                                && engines.supports_server(&profile.engine)
                        })
                        .map(|profile| NativeSqlScope {
                            engine: profile.engine.clone(),
                            database: database.clone(),
                            schema: endpoint
                                .schema
                                .as_ref()
                                .filter(|schema| kind != Kind::Sync || !schema.is_empty())
                                .cloned(),
                        })
                };
                let source = TransferChoice {
                    requested_scope: selected_scope(&draft.source),
                    connection_id: draft.source.connection_id.clone(),
                    table: table.map(|t| t.source_table.clone()),
                };
                let target = draft.target.as_ref().map(|endpoint| TransferChoice {
                    requested_scope: if !file_profile {
                        selected_scope(endpoint)
                    } else {
                        None
                    },
                    connection_id: endpoint.connection_id.clone(),
                    table: table
                        .filter(|table| !database_profile || !table.create_new)
                        .map(|t| t.target_table.clone()),
                });
                form.restoring = Some(draft);
                state.step = MigrationStep::Endpoints;
                if state.tool == NativeTool::SchemaDiff {
                    state.schema_objects.clear();
                }
                state.sync_recovery_scope = None;
                state.sql_file.invalidate();
                self.desktop.discard_native_transfer_sql_file_review();
                self.choose_transfer(TransferSide::Source, source);
                if let Some(target) = target {
                    self.choose_transfer(TransferSide::Target, target);
                } else {
                    self.choose_migration_connection(TransferSide::Target, String::new());
                }
                self.finish_migration_profile_load();
            }
            Err(error) => form.error = Some(error.message().into()),
        }
    }

    pub(crate) fn finish_migration_profile_load(&mut self) {
        let state = &mut self.native_transfer;
        if state.source.loading || state.target.loading {
            return;
        }
        let Some(draft) = state.profiles.restoring.take() else {
            return;
        };
        let matches =
            |catalog: Option<&TransferCatalog>, endpoint: &Endpoint, table: Option<&str>| {
                catalog.is_some_and(|catalog| {
                    let database = catalog
                        .sql_scope
                        .as_ref()
                        .map_or("main", |scope| &scope.database);
                    catalog.choice.connection_id == endpoint.connection_id
                        && endpoint
                            .database
                            .as_deref()
                            .is_none_or(|selected| selected == database)
                        && (if let Some(scope) = &catalog.sql_scope {
                            scope.schema == endpoint.schema
                                || (!matches!(&draft.options, Options::Schema(_))
                                    && endpoint.schema.as_deref().is_none_or(str::is_empty))
                        } else {
                            matches!(endpoint.schema.as_deref(), None | Some("" | "main"))
                        })
                        && table.is_none_or(|table| catalog.choice.table.as_deref() == Some(table))
                })
            };
        let database_profile = matches!(&draft.options, Options::Transfer(options)
            if matches!(options.destination, TransferDestination::Database))
            && self.desktop.supports_native_database_transfer();
        let table = (!matches!(&draft.options, Options::Schema(_)))
            .then(|| draft.tables.iter().find(|table| table.enabled))
            .flatten();
        if !matches(
            state.source.catalog.as_ref(),
            &draft.source,
            table.map(|t| t.source_table.as_str()),
        ) || !draft.target.as_ref().is_none_or(|target| {
            matches(
                state.target.catalog.as_ref(),
                target,
                table
                    .filter(|table| !database_profile || !table.create_new)
                    .map(|t| t.target_table.as_str()),
            )
        }) {
            if state.tool == NativeTool::SchemaDiff {
                state.step = MigrationStep::Endpoints;
                state.profiles.focus_action = Some("schema-diff-source-connection-field-trigger");
            }
            state.profiles.error = Some(Error::UnsupportedScope.message().into());
            return;
        }
        state.profiles.name = TextEdit::new(draft.name);
        match draft.options {
            Options::Sync(options) => {
                let mut sources = std::collections::BTreeSet::new();
                let mut targets = std::collections::BTreeSet::new();
                let tables_current = state
                    .source
                    .catalog
                    .as_ref()
                    .zip(state.target.catalog.as_ref())
                    .is_some_and(|(source, target)| {
                        draft.tables.iter().all(|table| {
                            source.tables.contains(&table.source_table)
                                && target.tables.contains(&table.target_table)
                                && sources.insert(&table.source_table)
                                && targets.insert(&table.target_table)
                        })
                    });
                if !tables_current {
                    state.profiles.error = Some(Error::UnsupportedScope.message().into());
                    return;
                }
                state.profiles.sync_options = options;
                state.source_selections = draft
                    .tables
                    .iter()
                    .filter_map(|table| {
                        table.source_selection.has_selection().then(|| {
                            (
                                table.source_table.clone(),
                                crate::native_transfer_source::SourceDraft::load(
                                    &table.source_selection,
                                ),
                            )
                        })
                    })
                    .collect();
                if !draft.tables.is_empty() {
                    state.sync_excluded_tables = draft
                        .tables
                        .iter()
                        .filter(|table| !table.enabled)
                        .map(|table| table.source_table.clone())
                        .collect();
                    state.sync_profile_pairs = Some(
                        draft
                            .tables
                            .into_iter()
                            .map(|table| datazen_ui_api::native_data_sync::TablePair {
                                source_table: table.source_table,
                                target_table: table.target_table,
                            })
                            .collect(),
                    );
                }
            }
            Options::Schema(mut options) => {
                let source = std::mem::take(&mut options.source_objects);
                let target = std::mem::take(&mut options.target_objects);
                let tables: Vec<_> = draft
                    .tables
                    .into_iter()
                    .filter(|table| table.enabled)
                    .map(|table| table.source_table)
                    .collect();
                state.step = MigrationStep::Objects;
                let target_only = std::mem::take(&mut options.target_only_tables);
                if !state.restore_schema_tables(&tables, &target_only) {
                    state.profiles.focus_action = Some("schema-diff-back");
                    state.profiles.error =
                        Some(datazen_ui_api::native_schema_config::MISSING_TABLE.into());
                    return;
                }
                state.profiles.schema_options = options;
                state.profiles.focus_action = Some(
                    if tables.is_empty()
                        && target_only.is_empty()
                        && source.is_empty()
                        && target.is_empty()
                    {
                        "schema-diff-back"
                    } else {
                        "native-schema-compare"
                    },
                );
                state.profiles.status = Some("profile.loaded");
                state.schema_config.strict_object_restore = true;
                self.load_schema_objects(Some((source, target)), true);
                return;
            }
            Options::Transfer(options) => {
                state.sql_file.destination = None;
                state.sql_file.batch_size = TextEdit::new(options.batch_size.to_string());
                state.sql_file.active =
                    matches!(options.destination, TransferDestination::SqlFile { .. });
                if let TransferDestination::SqlFile {
                    dialect,
                    encoding,
                    compression,
                    database,
                    schema,
                } = &options.destination
                {
                    state.sql_file.mode = options.mode;
                    state.sql_file.dialect = dialect.clone();
                    state.sql_file.encoding = *encoding;
                    state.sql_file.compression = *compression;
                    state.sql_file.database = TextEdit::new(database.clone().unwrap_or_default());
                    state.sql_file.schema = TextEdit::new(schema.clone().unwrap_or_default());
                    if let Some(catalog) = state.source.catalog.as_ref() {
                        if draft
                            .tables
                            .iter()
                            .any(|table| !catalog.tables.contains(&table.source_table))
                        {
                            state.profiles.error = Some(Error::UnsupportedScope.message().into());
                            return;
                        }
                        state.sql_file.load_tables(catalog, &draft.tables);
                    }
                } else if database_profile {
                    let loaded = state
                        .source
                        .catalog
                        .as_ref()
                        .zip(state.target.catalog.as_ref())
                        .is_some_and(|(source, target)| {
                            state
                                .database_transfer
                                .load_profile(source, target, &draft.tables)
                        });
                    if !loaded {
                        state.profiles.error = Some(Error::UnsupportedScope.message().into());
                        return;
                    }
                } else if let Some(table) = table {
                    state.pairs = table.columns.clone();
                }
                state.source_selections = draft
                    .tables
                    .iter()
                    .filter_map(|table| {
                        table.source_selection.has_selection().then(|| {
                            (
                                table.source_table.clone(),
                                crate::native_transfer_source::SourceDraft::load(
                                    &table.source_selection,
                                ),
                            )
                        })
                    })
                    .collect();
                state.profiles.transfer_options = options;
            }
        }
        state.profiles.status = Some("profile.loaded");
    }

    pub(crate) fn restore_migration_profile_focus(&mut self, tx: &mut Tx) {
        let form = &mut self.native_transfer.profiles;
        if !form.busy() && !self.native_transfer.schema_objects.busy() && form.error.is_none() {
            if let Some(key) = form.focus_action.take() {
                tx.focus(key, true);
            }
        }
    }
}

fn control_key(tool: NativeTool, action: &str) -> Option<&'static str> {
    match (tool, action) {
        (NativeTool::Transfer, "load") => Some("data-transfer-profile-load"),
        (NativeTool::Transfer, "save") => Some("data-transfer-profile-save"),
        (NativeTool::SyncPreview, "load") => Some("data-sync-profile-load"),
        (NativeTool::SyncPreview, "save") => Some("data-sync-profile-save"),
        (NativeTool::SyncPreview, "delete") => Some("data-sync-profile-delete"),
        (NativeTool::SchemaDiff, "load") => Some("schema-diff-profile-load"),
        (NativeTool::SchemaDiff, "save") => Some("schema-diff-profile-save"),
        (NativeTool::SchemaDiff, "delete") => Some("schema-diff-profile-delete"),
        _ => None,
    }
}
