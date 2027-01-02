use crate::native_schema_objects_state::SchemaObjectsForm;
use crate::native_schema_tables::SchemaTables;
use crate::native_transfer_state::{EndpointState, MigrationStep, NativeTool, NativeTransferState};
use crate::state_def::AppState;
use datazen_ui_api::{
    native_migration_profiles::SchemaOptions,
    native_schema_config::{Config, MAX_BYTES, MISSING_TABLE},
    native_schema_deploy::{ObjectCatalog, SchemaEndpoints},
    native_transfer::{TransferCatalog, TransferChoice, TransferSide},
    AdapterJob,
};
use rune::{FileDialogOptions, TextEdit, Tx};

pub(crate) const IMPORT_ACTION: &str = "schema-diff-import-config";
pub(crate) const EXPORT_ACTION: &str = "schema-diff-export-config";

#[derive(Default)]
pub(crate) struct SchemaConfigForm {
    pub import_open: bool,
    pub text: TextEdit,
    pub text_height: Option<f32>,
    pub import_error: Option<String>,
    pub export_error: Option<String>,
    pub exported: bool,
    pub strict_object_restore: bool,
    pending_import: Option<Import>,
    pending_export: Option<ExportPhase>,
    export_epoch: u64,
    restore_export_focus: bool,
}

struct Import {
    config: Config,
    source: ImportCatalog,
    target: ImportCatalog,
    objects: Option<ImportObjects>,
}

struct ImportCatalog {
    epoch: u32,
    catalog: Option<TransferCatalog>,
}

struct ImportObjects {
    epoch: u64,
    endpoints: SchemaEndpoints,
    source: Option<TransferCatalog>,
    target: Option<TransferCatalog>,
    tables: SchemaTables,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ExportPhase {
    Picker(u64),
    Write(u64),
}

impl SchemaConfigForm {
    pub fn importing(&self) -> bool {
        self.pending_import.is_some()
    }

    pub fn exporting(&self) -> bool {
        self.pending_export.is_some()
    }

    pub(crate) fn receive_catalog(
        &mut self,
        side: TransferSide,
        epoch: u32,
        result: Result<TransferCatalog, String>,
    ) {
        let Some(import) = &mut self.pending_import else {
            return;
        };
        let slot = match side {
            TransferSide::Source => &mut import.source,
            TransferSide::Target => &mut import.target,
        };
        if slot.epoch != epoch || slot.catalog.is_some() || import.objects.is_some() {
            return;
        }
        match result {
            Ok(catalog) => slot.catalog = Some(catalog),
            Err(error) => self.reject(error),
        }
    }

    pub(crate) fn awaiting_catalog(&self, side: TransferSide, epoch: u32) -> bool {
        self.pending_import.as_ref().is_some_and(|import| {
            let slot = match side {
                TransferSide::Source => &import.source,
                TransferSide::Target => &import.target,
            };
            slot.epoch == epoch
        })
    }

    fn reject(&mut self, error: impl Into<String>) {
        self.pending_import = None;
        self.import_error = Some(error.into());
    }
}

impl AppState {
    pub(crate) fn begin_schema_config_import(&mut self) {
        let state = &mut self.tools.native_transfer;
        if state.tool != NativeTool::SchemaDiff
            || state.step != MigrationStep::Plan
            || state.busy()
            || state.profiles.busy()
            || state.schema_config.import_open
            || state.schema_deployment.saving_profile
        {
            return;
        }
        state.schema_config.import_open = true;
        state.schema_config.import_error = None;
        state.schema_config.text = TextEdit::default();
        state.schema_config.text_height = None;
    }

    pub(crate) fn close_schema_config_import(&mut self, tx: &mut Tx) {
        let form = &mut self.tools.native_transfer.schema_config;
        form.pending_import = None;
        form.import_open = false;
        form.import_error = None;
        form.text = TextEdit::default();
        tx.focus(IMPORT_ACTION, true);
    }

    pub(crate) fn resize_schema_config_text(&mut self, height: f32) {
        let form = &mut self.tools.native_transfer.schema_config;
        if form.import_open && !form.importing() {
            form.text_height = Some(height);
        }
    }

    pub(crate) fn schema_config_text(&mut self) -> &mut TextEdit {
        let form = &mut self.tools.native_transfer.schema_config;
        form.import_error = None;
        &mut form.text
    }

    pub(crate) fn apply_schema_config_import(&mut self) {
        let native = &self.tools.native_transfer;
        if !native.schema_config.import_open
            || native.schema_config.importing()
            || native.step != MigrationStep::Plan
            || native.busy()
            || native.profiles.busy()
            || native.source.loading
            || native.target.loading
        {
            return;
        }
        let config = match Config::parse(&native.schema_config.text.text) {
            Ok(config) => config,
            Err(error) => {
                let text = &native.schema_config.text.text;
                let message = (text.len() <= MAX_BYTES)
                    .then(|| serde_json::from_str::<serde_json::Value>(text).err())
                    .flatten()
                    .map_or_else(|| error.to_owned(), |error| error.to_string());
                self.tools.native_transfer.schema_config.reject(message);
                return;
            }
        };
        let engine = |id: &str| {
            self.visible_profile(id)
                .map(|profile| profile.engine.as_str())
        };
        let engines = self.desktop.native_migration_engines();
        let Some(dialect) = engine(&config.source_connection_id).filter(|dialect| {
            engines.supports(dialect, true)
                && Some(*dialect) == engine(&config.target_connection_id)
        }) else {
            self.tools.native_transfer
                .schema_config
                .reject("Select two available saved connections of the same database engine.");
            return;
        };
        let file = engines.is_file(&dialect);
        if file
            && [
                (&config.source_database, &config.source_schema),
                (&config.target_database, &config.target_schema),
            ]
            .into_iter()
            .any(|(db, schema)| !engines.valid_file_scope(db.as_deref(), schema.as_deref()))
        {
            self.tools.native_transfer
                .schema_config
                .reject("The saved connection scopes are unavailable.");
            return;
        }
        let dialect = dialect.to_owned();
        self.invalidate_schema_plan();
        let native = &mut self.tools.native_transfer;
        let source = native.source.reserve_catalog_epoch();
        let target = native.target.reserve_catalog_epoch();
        let jobs = [
            (
                TransferSide::Source,
                source,
                &config.source_connection_id,
                &config.source_database,
                &config.source_schema,
                &native.source,
            ),
            (
                TransferSide::Target,
                target,
                &config.target_connection_id,
                &config.target_database,
                &config.target_schema,
                &native.target,
            ),
        ]
        .map(|(side, epoch, id, database, schema, previous)| {
            let requested_scope = database.as_ref().filter(|_| !file).map(|database| {
                datazen_ui_api::native_transfer::NativeSqlScope {
                    engine: dialect.clone(),
                    database: database.clone(),
                    schema: schema.clone(),
                }
            });
            let choice = TransferChoice {
                requested_scope,
                connection_id: id.clone(),
                table: None,
            };
            if file {
                let expected_file = previous
                    .catalog
                    .as_ref()
                    .filter(|catalog| catalog.choice.connection_id == *id)
                    .map(|catalog| catalog.identity.clone());
                AdapterJob::ReadFileSchemaCatalog {
                    epoch,
                    side,
                    choice,
                    expected_file,
                }
            } else {
                AdapterJob::ReadNativeTransfer {
                    epoch,
                    side,
                    choice,
                    allow_sql: true,
                }
            }
        });
        native.schema_config.import_error = None;
        native.schema_config.pending_import = Some(Import {
            config,
            source: ImportCatalog {
                epoch: source,
                catalog: None,
            },
            target: ImportCatalog {
                epoch: target,
                catalog: None,
            },
            objects: None,
        });
        for job in jobs {
            if !self.desktop.begin_job(job) {
                self.tools.native_transfer
                    .schema_config
                    .reject("Could not start the schema catalog read.");
                return;
            }
        }
    }

    pub(crate) fn finish_schema_config_import(&mut self) {
        let native = &mut self.tools.native_transfer;
        let Some(import) = &mut native.schema_config.pending_import else {
            return;
        };
        if import.objects.is_some()
            || import.source.catalog.is_none()
            || import.target.catalog.is_none()
        {
            return;
        }
        let mut staged = NativeTransferState::default();
        staged.source.catalog = import.source.catalog.take();
        staged.target.catalog = import.target.catalog.take();
        let verify_scope = |previous,
                            incoming: &crate::native_transfer_state::EndpointState,
                            id,
                            database: Option<&str>,
                            schema: Option<&str>| {
            if let (Some(database), Some(catalog)) = (database, incoming.catalog.as_ref()) {
                if let Some(scope) = &catalog.sql_scope {
                    return catalog.choice.connection_id == id
                        && !catalog.identity.is_empty()
                        && scope.database == database
                        && schema.is_none_or(|schema| scope.schema.as_deref() == Some(schema));
                }
            }
            matches_previous_scope(previous, incoming, id)
        };
        let verified = verify_scope(
            &native.source,
            &staged.source,
            &import.config.source_connection_id,
            import.config.source_database.as_deref(),
            import.config.source_schema.as_deref(),
        ) && verify_scope(
            &native.target,
            &staged.target,
            &import.config.target_connection_id,
            import.config.target_database.as_deref(),
            import.config.target_schema.as_deref(),
        ) && !staged.schema_cross_dialect();
        let Some(endpoints) = staged.schema_endpoints().filter(|_| verified) else {
            native
                .schema_config
                .reject("The saved connection scopes are no longer available.");
            return;
        };
        if !staged.restore_schema_tables(&import.config.tables, &import.config.target_only_tables) {
            native.schema_config.reject(MISSING_TABLE);
            return;
        }
        let epoch = native.schema_objects.picker.reserve_load();
        import.objects = Some(ImportObjects {
            epoch,
            endpoints: endpoints.clone(),
            source: staged.source.catalog,
            target: staged.target.catalog,
            tables: staged.schema_tables,
        });
        if !self
            .desktop
            .begin_job(AdapterJob::ReadNativeSchemaObjects { epoch, endpoints })
        {
            self.tools.native_transfer
                .schema_config
                .reject("Could not start the schema object catalog read.");
        }
    }

    pub(crate) fn schema_config_waits_for_objects(&self, epoch: u64) -> bool {
        self.tools.native_transfer
            .schema_config
            .pending_import
            .as_ref()
            .and_then(|import| import.objects.as_ref())
            .is_some_and(|objects| objects.epoch == epoch)
    }

    pub(crate) fn finish_schema_config_objects(
        &mut self,
        result: Result<(ObjectCatalog, ObjectCatalog), String>,
    ) {
        let native = &mut self.tools.native_transfer;
        let Some(import) = native.schema_config.pending_import.take() else {
            return;
        };
        let Some(objects) = import.objects else {
            return;
        };
        let config = import.config;
        let installed = SchemaObjectsForm::restore_import(
            &native.schema_objects,
            objects.epoch,
            objects.endpoints,
            result,
            (config.source_objects, config.target_objects),
        );
        let objects_form = match installed {
            Ok(form) => form,
            Err(error) => {
                native.schema_config.reject(error);
                return;
            }
        };
        native.source.install_import_catalog(objects.source);
        native.target.install_import_catalog(objects.target);
        native.schema_tables = objects.tables;
        native.schema_objects = objects_form;
        native.schema_diff = None;
        native.schema_error = None;
        native.profiles.error = None;
        native.profiles.status = None;
        native.profiles.schema_options = SchemaOptions {
            allow_destructive: config.allow_destructive,
            include_indexes: config.include_indexes,
            require_rollback: config.require_rollback,
            ..Default::default()
        };
        let has_selection = native.schema_objects.has_selection()
            || !config.tables.is_empty()
            || !config.target_only_tables.is_empty();
        native.profiles.focus_action = Some(if has_selection {
            "native-schema-compare"
        } else {
            "schema-diff-back"
        });
        native.schema_config.import_open = false;
        native.schema_config.text = TextEdit::default();
        native.step = MigrationStep::Objects;
    }

    fn current_schema_config(&self) -> Result<(SchemaEndpoints, Config), &'static str> {
        let native = &self.tools.native_transfer;
        let endpoints = native
            .schema_endpoints()
            .ok_or("schemaDiff.invalidConfig")?;
        let (source_objects, target_objects) = native.schema_objects.selected();
        let (tables, target_only_tables) = native.schema_table_config_names();
        let options = &native.profiles.schema_options;
        let requested_scope = endpoints
            .source
            .sql_scope
            .as_ref()
            .filter(|_| endpoints.source.explicit_scope);
        let target_scope = endpoints
            .target
            .sql_scope
            .as_ref()
            .filter(|_| endpoints.target.explicit_scope);
        let config = Config {
            version: 2,
            target_database: target_scope.map(|scope| scope.database.clone()),
            target_schema: target_scope.and_then(|scope| scope.schema.clone()),
            source_database: requested_scope.map(|scope| scope.database.clone()),
            source_schema: requested_scope.and_then(|scope| scope.schema.clone()),
            source_connection_id: endpoints.source.connection_id.clone(),
            target_connection_id: endpoints.target.connection_id.clone(),
            tables,
            target_only_tables,
            source_objects,
            target_objects,
            allow_destructive: options.allow_destructive,
            include_indexes: options.include_indexes,
            require_rollback: options.require_rollback,
        };
        config.validate()?;
        Ok((endpoints, config))
    }

    pub(crate) fn export_schema_config(&mut self, tx: &mut Tx) {
        let native = &self.tools.native_transfer;
        if native.tool != NativeTool::SchemaDiff
            || native.step != MigrationStep::Plan
            || native.busy()
            || native.profiles.busy()
            || native.schema_config.exporting()
        {
            return;
        }
        let snapshot = match self.current_schema_config() {
            Ok(config) => config,
            Err(error) => {
                self.tools.native_transfer.schema_config.export_error =
                    Some(crate::i18n::t(error).to_owned());
                return;
            }
        };
        let form = &mut self.tools.native_transfer.schema_config;
        form.export_epoch = form.export_epoch.wrapping_add(1);
        let epoch = form.export_epoch;
        form.pending_export = Some(ExportPhase::Picker(epoch));
        form.export_error = None;
        form.exported = false;
        let options = FileDialogOptions {
            title: crate::i18n::t("schemaDiff.exportConfig").to_owned(),
            file_name: Some("schema-diff-config.json".into()),
            ..Default::default()
        }
        .filter("JSON", &["json"]);
        tx.save_file(options, move |state: &mut AppState, answer, tx| {
            if state.tools.native_transfer.schema_config.pending_export
                != Some(ExportPhase::Picker(epoch))
            {
                return;
            }
            state.tools.native_transfer.schema_config.pending_export = None;
            tx.focus(EXPORT_ACTION, true);
            let Ok(Some(destination)) = answer else {
                if answer.is_err() {
                    state.tools.native_transfer.schema_config.export_error =
                        Some(crate::i18n::t("schemaDiff.exportConfigFailed").into());
                }
                return;
            };
            if state.tools.native_transfer.step != MigrationStep::Plan
                || state.current_schema_config().ok().as_ref() != Some(&snapshot)
            {
                state.tools.native_transfer.schema_config.export_error = Some(
                    "The selected schema changed. Export the updated configuration again.".into(),
                );
                return;
            }
            let (endpoints, config) = snapshot.clone();
            if state.desktop.begin_job(AdapterJob::SaveNativeSchemaConfig {
                epoch,
                endpoints,
                config,
                destination,
            }) {
                state.tools.native_transfer.schema_config.pending_export =
                    Some(ExportPhase::Write(epoch));
            } else {
                state.tools.native_transfer.schema_config.export_error =
                    Some(crate::i18n::t("schemaDiff.exportConfigFailed").into());
            }
        });
    }

    pub(crate) fn schema_config_saved(&mut self, epoch: u64, result: Result<(), String>) {
        let form = &mut self.tools.native_transfer.schema_config;
        if form.pending_export != Some(ExportPhase::Write(epoch)) {
            return;
        }
        form.pending_export = None;
        form.exported = result.is_ok();
        form.export_error = result.err();
        form.restore_export_focus = true;
    }

    pub(crate) fn restore_schema_config_focus(&mut self, tx: &mut Tx) {
        if std::mem::take(&mut self.tools.native_transfer.schema_config.restore_export_focus)
            && self.tools.native_transfer.step == MigrationStep::Plan
        {
            tx.focus(EXPORT_ACTION, true);
        }
    }
}
fn matches_previous_scope(
    previous: &EndpointState,
    proposed: &EndpointState,
    connection_id: &str,
) -> bool {
    proposed.catalog.as_ref().is_some_and(|catalog| {
        catalog.choice.connection_id == connection_id
            && !catalog.identity.is_empty()
            && previous
                .catalog
                .as_ref()
                .filter(|earlier| earlier.choice.connection_id == connection_id)
                .is_none_or(|earlier| {
                    earlier.identity == catalog.identity && earlier.sql_scope == catalog.sql_scope
                })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::{
        native_schema_deploy::{ObjectCatalog, SchemaObject},
        native_transfer::TransferCatalog,
        AdapterDelivery, ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, TablePage,
    };
    use std::{cell::RefCell, rc::Rc};

    struct Desktop(Rc<RefCell<Vec<AdapterJob>>>);

    datazen_ui_api::default_desktop_ports!(Desktop, except TransferPort);

    impl datazen_ui_api::ports::ConnectionPort for Desktop {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(vec![])
        }
    }

    impl datazen_ui_api::ports::TablePort for Desktop {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            panic!("import only reads schema catalogs")
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("import does not write rows")
        }
    }

    impl datazen_ui_api::ports::TransferPort for Desktop {
        fn native_migration_engines(&self) -> datazen_ui_api::native_transfer::MigrationEngines {
            crate::native_transfer_state::engines::test_engines()
        }

        fn supports_native_schema_deploy(&self) -> bool {
            true
        }
    }

    impl DesktopAdapter for Desktop {
        fn begin_job(&mut self, job: AdapterJob) -> bool {
            self.0.borrow_mut().push(job);
            true
        }
    }

    fn restore(present: bool) -> (AppState, Rc<RefCell<Vec<AdapterJob>>>) {
        let mut state = AppState::default();
        let jobs = Rc::new(RefCell::new(Vec::new()));
        state.desktop = Box::new(Desktop(jobs.clone()));
        state.connection.desktop_connections = Some(
            ["source", "target"]
                .into_iter()
                .map(|id| ConnectionProfile {
                    id: id.to_owned(),
                    name: id.to_owned(),
                    engine: "sqlite".into(),
                    host: None,
                })
                .collect(),
        );
        state.tools.native_transfer.tool = NativeTool::SchemaDiff;
        state.tools.native_transfer.step = MigrationStep::Plan;
        state.begin_schema_config_import();
        state.schema_config_text().text = "{not JSON}".into();
        state.apply_schema_config_import();
        assert!(state.tools.native_transfer.schema_config.import_open);
        assert!(state.tools.native_transfer.schema_config.import_error.is_some());
        assert!(jobs.borrow().is_empty());
        state.schema_config_text().text = r#"{"version":2,"sourceConnectionId":"source","targetConnectionId":"target","tables":["entries","audit"],"targetOnlyTables":["archive"],"sourceObjects":[{"kind":"view","name":"entry_view"}],"allowDestructive":true,"includeIndexes":false,"requireRollback":true}"#.into();
        state.apply_schema_config_import();
        assert!(state.tools.native_transfer.schema_config.import_open);
        assert!(state.tools.native_transfer.schema_config.importing());
        assert!(state.tools.native_transfer.step == MigrationStep::Plan);
        let queued = jobs.take();
        assert_eq!(queued.len(), 2);
        for job in queued {
            let AdapterJob::ReadFileSchemaCatalog {
                epoch,
                side,
                mut choice,
                expected_file,
            } = job
            else {
                panic!("expected approved catalog read");
            };
            assert!(choice.table.is_none() && expected_file.is_none());
            choice.table = Some("audit".into());
            let mut tables = vec!["audit".into(), "entries".into()];
            if side == TransferSide::Target {
                tables.push("archive".into());
            }
            state.deliver_host_job(AdapterDelivery::FileSchemaCatalogRead {
                epoch,
                side,
                result: Ok(TransferCatalog {
                    scope_databases: Vec::new(),
                    scope_schemas: Vec::new(),
                    choice,
                    identity: format!("{}-file", side.key()),
                    tables,
                    columns: vec!["id".into()],
                    column_types: Vec::new(),
                    primary_keys: vec!["id".into()],
                    read_only: false,
                    sql_scope: None,
                }),
            });
        }
        let [AdapterJob::ReadNativeSchemaObjects { epoch, endpoints }]: [AdapterJob; 1] = jobs
            .take()
            .try_into()
            .ok()
            .unwrap_or_else(|| panic!("expected one object read"))
        else {
            panic!("expected current selected scope object read")
        };
        assert!(state.tools.native_transfer.schema_config.import_open);
        assert!(state.tools.native_transfer.step == MigrationStep::Plan);
        assert_eq!(endpoints.source.identity, "source-file");
        assert_eq!(endpoints.target.identity, "target-file");
        state.deliver_host_job(AdapterDelivery::NativeSchemaObjectsRead {
            epoch,
            result: Ok((
                ObjectCatalog {
                    objects: if present {
                        vec![SchemaObject {
                            kind: "view".into(),
                            schema: None,
                            name: "entry_view".into(),
                            signature: None,
                            target_schema: None,
                            target_name: None,
                        }]
                    } else {
                        Vec::new()
                    },
                    errors: Vec::new(),
                },
                ObjectCatalog::default(),
            )),
        });
        assert!(jobs.borrow().is_empty());
        (state, jobs)
    }

    #[test]
    fn react_config_revalidates_both_saved_scopes_and_restores_exact_picks() {
        let (state, _) = restore(true);
        let native = &state.tools.native_transfer;
        assert_eq!(
            native.schema_table_config_names(),
            (
                vec!["audit".into(), "entries".into()],
                vec!["archive".into()]
            )
        );
        assert_eq!(native.schema_objects.selected().0[0].name, "entry_view");
        assert!(native.profiles.schema_options.allow_destructive);
        assert!(!native.profiles.schema_options.include_indexes);
        assert!(native.profiles.schema_options.require_rollback);
        assert!(native.profiles.error.is_none());
        assert!(!native.schema_config.import_open);
        assert!(native.schema_config.text.text.is_empty());
        assert!(native.step == MigrationStep::Objects);
    }

    #[test]
    fn portable_config_requests_and_verifies_an_explicit_target_scope() {
        let jobs = Rc::new(RefCell::new(Vec::new()));
        let mut state = AppState::default();
        state.desktop = Box::new(Desktop(jobs.clone()));
        state.connection.desktop_connections = Some(
            ["source", "target"]
                .into_iter()
                .map(|id| ConnectionProfile {
                    id: id.into(),
                    name: id.into(),
                    engine: "postgresql".into(),
                    host: None,
                })
                .collect(),
        );
        state.tools.native_transfer.tool = NativeTool::SchemaDiff;
        state.tools.native_transfer.step = MigrationStep::Plan;
        state.begin_schema_config_import();
        state.schema_config_text().text = r#"{"version":2,"sourceConnectionId":"source","targetConnectionId":"target","sourceDatabase":"source_db","sourceSchema":"audit","targetDatabase":"target_db","targetSchema":"staging"}"#.into();
        state.apply_schema_config_import();
        let reads = jobs.take();
        assert_eq!(reads.len(), 2);
        for job in reads {
            let AdapterJob::ReadNativeTransfer {
                epoch,
                side,
                choice,
                allow_sql: true,
            } = job
            else {
                panic!("expected an explicit SQL catalog read");
            };
            let scope = choice.requested_scope.as_ref().unwrap();
            if side == TransferSide::Target {
                assert_eq!(scope.database, "target_db");
                assert_eq!(scope.schema.as_deref(), Some("staging"));
            }
            let mut returned_scope = scope.clone();
            if side == TransferSide::Target {
                returned_scope.schema = Some("public".into());
            }
            state.deliver_host_job(AdapterDelivery::NativeTransferRead {
                epoch,
                side,
                result: Ok(TransferCatalog {
                    scope_databases: Vec::new(),
                    scope_schemas: Vec::new(),
                    choice,
                    identity: returned_scope.database.clone(),
                    tables: Vec::new(),
                    columns: Vec::new(),
                    column_types: Vec::new(),
                    primary_keys: Vec::new(),
                    read_only: false,
                    sql_scope: Some(returned_scope),
                }),
            });
        }
        assert!(state.tools.native_transfer.schema_config.import_error.is_some());
        assert!(state.tools.native_transfer.target.catalog.is_none());
        assert!(jobs.borrow().is_empty());
    }

    #[test]
    fn removed_config_object_does_not_leave_a_partial_deployable_selection() {
        let (state, _) = restore(false);
        let native = &state.tools.native_transfer;
        assert!(native.selected_schema_tables().is_empty());
        assert!(!native.schema_objects.has_selection());
        assert!(native
            .schema_config
            .import_error
            .as_ref()
            .is_some_and(|error| error.contains("missing")));
        assert!(native.schema_config.import_open);
        assert!(!native.schema_config.importing());
        assert!(native.schema_config.text.text.contains("entry_view"));
        assert!(native.step == MigrationStep::Plan);
    }

    #[test]
    fn native_schema_config_dialog_cancel_and_export_own_the_current_selection() {
        fn view(state: &AppState, _: &mut rune::Cx<AppState>) -> rune::El {
            crate::views::native_transfer::wizard::view(
                state,
                "native-schema-diff-window",
                Some([0.0, 0.0, 900.0, 640.0]),
                rune::ChromeInsets::default(),
                false,
            )
        }
        let (mut state, jobs) = restore(true);
        state.tools.native_transfer.step = MigrationStep::Plan;
        let mut runtime =
            rune::Runtime::new(state, view, (900.0, 640.0), rune::Env::new(false, 1.0));
        let press = |runtime: &mut rune::Runtime<AppState>, key| {
            runtime.frame(0.0);
            runtime.settle_all();
            let (x, y) = runtime.find(key).unwrap_or_else(|| panic!("missing {key}"));
            runtime.pointer_down(x, y);
            runtime.pointer_up(x, y);
            runtime.frame(0.0);
        };
        press(&mut runtime, IMPORT_ACTION);
        assert!(runtime.state.tools.native_transfer.schema_config.import_open);
        press(&mut runtime, "schema-diff-import-config-dialog-cancel");
        assert!(!runtime.state.tools.native_transfer.schema_config.import_open);
        assert!(runtime
            .elements()
            .iter()
            .any(|node| { node.focused && node.key.as_deref() == Some(IMPORT_ACTION) }));
        press(&mut runtime, EXPORT_ACTION);
        let (kind, options) = runtime.file_dialog().expect("real config Save picker");
        assert_eq!(kind, rune::FileDialogKind::Save);
        assert_eq!(
            options.file_name.as_deref(),
            Some("schema-diff-config.json")
        );
        crate::test_support::answer_save_dialog(&mut runtime, None);
        assert!(jobs.borrow().is_empty());
        press(&mut runtime, EXPORT_ACTION);
        crate::test_support::answer_save_dialog(
            &mut runtime,
            Some("/tmp/selected-schema-config.json"),
        );
        let [AdapterJob::SaveNativeSchemaConfig {
            epoch,
            endpoints,
            config,
            destination,
        }]: [AdapterJob; 1] = jobs
            .take()
            .try_into()
            .ok()
            .unwrap_or_else(|| panic!("expected a file save job"))
        else {
            panic!("expected a file save job")
        };
        assert_eq!(
            destination,
            std::path::Path::new("/tmp/selected-schema-config.json")
        );
        assert_eq!(endpoints.source.identity, "source-file");
        assert_eq!(config.tables, ["audit", "entries"]);
        assert_eq!(config.target_only_tables, ["archive"]);
        assert_eq!(config.source_objects[0].name, "entry_view");
        runtime
            .state
            .deliver_host_job(AdapterDelivery::NativeSchemaConfigSaved {
                epoch,
                result: Ok(()),
            });
        runtime.frame(0.0);
        assert!(runtime.state.tools.native_transfer.schema_config.exported);
    }
}
