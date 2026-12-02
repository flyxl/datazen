use crate::native_transfer_state::{MigrationStep, NativeTool};
use crate::state_def::AppState;
use datazen_ui_api::{
    AdapterJob,
    native_migration_profiles::SchemaOptions,
    native_schema_config::{Config, MISSING_TABLE},
    native_schema_deploy::SchemaEndpoints,
    native_transfer::{TransferChoice, TransferSide},
};
use rune::{FileDialogOptions, TextEdit, Tx};

pub(crate) const IMPORT_ACTION: &str = "schema-diff-import-config";
pub(crate) const EXPORT_ACTION: &str = "schema-diff-export-config";

#[derive(Default)]
pub(crate) struct SchemaConfigForm {
    pub import_open: bool,
    pub text: TextEdit,
    pub import_error: Option<String>,
    pub export_error: Option<String>,
    pub exported: bool,
    pub strict_object_restore: bool,
    pending_import: Option<Config>,
    pending_export: Option<ExportPhase>,
    export_epoch: u64,
    restore_export_focus: bool,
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
}

impl AppState {
    pub(crate) fn begin_schema_config_import(&mut self) {
        let state = &mut self.native_transfer;
        if state.tool != NativeTool::SchemaDiff || state.busy() || state.profiles.busy() {
            return;
        }
        state.schema_config.import_open = true;
        state.schema_config.import_error = None;
        state.schema_config.text = TextEdit::default();
    }

    pub(crate) fn close_schema_config_import(&mut self, tx: &mut Tx) {
        let form = &mut self.native_transfer.schema_config;
        form.import_open = false;
        form.import_error = None;
        form.text = TextEdit::default();
        tx.focus(IMPORT_ACTION, true);
    }

    pub(crate) fn schema_config_text(&mut self) -> &mut TextEdit {
        let form = &mut self.native_transfer.schema_config;
        form.import_error = None;
        &mut form.text
    }

    pub(crate) fn apply_schema_config_import(&mut self) {
        let native = &self.native_transfer;
        if !native.schema_config.import_open || native.busy() || native.profiles.busy() {
            return;
        }
        let config = match Config::parse(&native.schema_config.text.text) {
            Ok(config) => config,
            Err(error) => {
                self.native_transfer.schema_config.import_error =
                    Some(crate::i18n::t(error).to_owned());
                return;
            }
        };
        let profiles = self.visible_connections();
        let engine = |id: &str| {
            profiles
                .iter()
                .find(|p| p.id == id)
                .map(|p| p.engine.as_str())
        };
        if !matches!(
            (engine(&config.source_connection_id), engine(&config.target_connection_id)),
            (Some(source), Some(target)) if source == target && matches!(source, "sqlite" | "postgresql" | "mysql")
        ) {
            self.native_transfer.schema_config.import_error =
                Some("Select two available saved connections of the same database engine.".into());
            return;
        }
        let choices = [
            (TransferSide::Source, config.source_connection_id.clone()),
            (TransferSide::Target, config.target_connection_id.clone()),
        ];
        self.invalidate_schema_plan();
        let native = &mut self.native_transfer;
        native.step = MigrationStep::Objects;
        native.schema_objects.clear();
        native.schema_config.import_open = false;
        native.schema_config.text = TextEdit::default();
        native.schema_config.pending_import = Some(config);
        native.profiles.error = None;
        native.profiles.status = None;
        for (side, connection_id) in choices {
            self.choose_transfer(
                side,
                TransferChoice {
                    connection_id,
                    table: None,
                },
            );
        }
        self.finish_schema_config_import();
    }

    pub(crate) fn finish_schema_config_import(&mut self) {
        let native = &mut self.native_transfer;
        if native.source.loading || native.target.loading {
            return;
        }
        let Some(config) = native.schema_config.pending_import.take() else {
            return;
        };
        if native.step != MigrationStep::Objects {
            return;
        }
        let verified = native.schema_endpoints().is_some_and(|endpoints| {
            !native.schema_cross_dialect()
                && endpoints.source.connection_id == config.source_connection_id
                && endpoints.target.connection_id == config.target_connection_id
        });
        if !verified {
            self.reject_schema_config_import("The saved connection scopes are no longer available.");
            return;
        }
        if !native.restore_schema_tables(&config.tables, &config.target_only_tables) {
            self.reject_schema_config_import(MISSING_TABLE);
            return;
        }

        native.profiles.schema_options = SchemaOptions {
            allow_destructive: config.allow_destructive,
            include_indexes: config.include_indexes,
            require_rollback: config.require_rollback,
            ..Default::default()
        };
        let no_selection = config.tables.is_empty()
            && config.target_only_tables.is_empty()
            && config.source_objects.is_empty()
            && config.target_objects.is_empty();
        native.profiles.focus_action = Some(if no_selection {
            "schema-diff-back"
        } else {
            "native-schema-compare"
        });
        native.schema_config.strict_object_restore = true;
        self.load_schema_objects(Some((config.source_objects, config.target_objects)), true);
    }

    fn reject_schema_config_import(&mut self, message: &str) {
        let native = &mut self.native_transfer;
        native.clear_schema_selection();
        native.schema_objects.clear();
        native.profiles.error = Some(message.into());
        native.profiles.focus_action = Some("schema-diff-back");
    }

    fn current_schema_config(&self) -> Result<(SchemaEndpoints, Config), &'static str> {
        let native = &self.native_transfer;
        let endpoints = native
            .schema_endpoints()
            .ok_or("schemaDiff.invalidConfig")?;
        let (source_objects, target_objects) = native.schema_objects.selected();
        let (tables, target_only_tables) = native.schema_table_config_names();
        let options = &native.profiles.schema_options;
        let config = Config {
            version: 2,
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
        let native = &self.native_transfer;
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
                self.native_transfer.schema_config.export_error =
                    Some(crate::i18n::t(error).to_owned());
                return;
            }
        };
        let form = &mut self.native_transfer.schema_config;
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
            if state.native_transfer.schema_config.pending_export
                != Some(ExportPhase::Picker(epoch))
            {
                return;
            }
            state.native_transfer.schema_config.pending_export = None;
            tx.focus(EXPORT_ACTION, true);
            let Ok(Some(destination)) = answer else {
                if answer.is_err() {
                    state.native_transfer.schema_config.export_error =
                        Some(crate::i18n::t("schemaDiff.exportConfigFailed").into());
                }
                return;
            };
            if state.native_transfer.step != MigrationStep::Plan
                || state.current_schema_config().ok().as_ref() != Some(&snapshot)
            {
                state.native_transfer.schema_config.export_error = Some(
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
                state.native_transfer.schema_config.pending_export =
                    Some(ExportPhase::Write(epoch));
            } else {
                state.native_transfer.schema_config.export_error =
                    Some(crate::i18n::t("schemaDiff.exportConfigFailed").into());
            }
        });
    }

    pub(crate) fn schema_config_saved(&mut self, epoch: u64, result: Result<(), String>) {
        let form = &mut self.native_transfer.schema_config;
        if form.pending_export != Some(ExportPhase::Write(epoch)) {
            return;
        }
        form.pending_export = None;
        form.exported = result.is_ok();
        form.export_error = result.err();
        form.restore_export_focus = true;
    }

    pub(crate) fn restore_schema_config_focus(&mut self, tx: &mut Tx) {
        if std::mem::take(&mut self.native_transfer.schema_config.restore_export_focus)
            && self.native_transfer.step == MigrationStep::Plan
        {
            tx.focus(EXPORT_ACTION, true);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::{
        AdapterDelivery, ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, TablePage,
        native_schema_deploy::{ObjectCatalog, SchemaObject},
        native_transfer::TransferCatalog,
    };
    use std::{cell::RefCell, rc::Rc};

    struct Desktop(Rc<RefCell<Vec<AdapterJob>>>);

    impl DesktopAdapter for Desktop {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(vec![])
        }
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
        fn supports_native_schema_deploy(&self) -> bool {
            true
        }
        fn begin_job(&mut self, job: AdapterJob) -> bool {
            self.0.borrow_mut().push(job);
            true
        }
    }

    fn restore(present: bool) -> (AppState, Rc<RefCell<Vec<AdapterJob>>>) {
        let mut state = AppState::default();
        let jobs = Rc::new(RefCell::new(Vec::new()));
        state.desktop = Box::new(Desktop(jobs.clone()));
        state.desktop_connections = Some(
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
        state.native_transfer.tool = NativeTool::SchemaDiff;
        state.native_transfer.step = MigrationStep::Plan;
        state.begin_schema_config_import();
        state.schema_config_text().text = "{not JSON}".into();
        state.apply_schema_config_import();
        assert!(state.native_transfer.schema_config.import_open);
        assert!(state.native_transfer.schema_config.import_error.is_some());
        assert!(jobs.borrow().is_empty());
        state.schema_config_text().text = r#"{"version":2,"sourceConnectionId":"source","targetConnectionId":"target","tables":["entries","audit"],"targetOnlyTables":["archive"],"sourceObjects":[{"kind":"view","name":"entry_view"}],"allowDestructive":true,"includeIndexes":false,"requireRollback":true}"#.into();
        state.apply_schema_config_import();
        assert!(!state.native_transfer.schema_config.import_open);
        assert!(state.native_transfer.step == MigrationStep::Objects);
        let queued = jobs.take();
        assert_eq!(queued.len(), 2);
        for job in queued {
            let AdapterJob::ReadSqliteSchemaCatalog { epoch, side, mut choice, expected_file } = job else {
                panic!("expected approved catalog read");
            };
            assert!(choice.table.is_none() && expected_file.is_none());
            choice.table = Some("audit".into());
            let mut tables = vec!["audit".into(), "entries".into()];
            if side == TransferSide::Target {
                tables.push("archive".into());
            }
            state.deliver_host_job(AdapterDelivery::SqliteSchemaCatalogRead {
                epoch,
                side,
                result: Ok(TransferCatalog {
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
        let native = &state.native_transfer;
        assert_eq!(native.schema_table_config_names(), (vec!["audit".into(), "entries".into()], vec!["archive".into()]));
        assert_eq!(native.schema_objects.selected().0[0].name, "entry_view");
        assert!(native.profiles.schema_options.allow_destructive);
        assert!(!native.profiles.schema_options.include_indexes);
        assert!(native.profiles.schema_options.require_rollback);
        assert!(native.profiles.error.is_none());
    }

    #[test]
    fn removed_config_object_does_not_leave_a_partial_deployable_selection() {
        let (state, _) = restore(false);
        let native = &state.native_transfer;
        assert!(native.selected_schema_tables().is_empty());
        assert!(!native.schema_objects.has_selection());
        assert!(
            native
                .profiles
                .error
                .as_ref()
                .is_some_and(|error| error.contains("missing"))
        );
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
        state.native_transfer.step = MigrationStep::Plan;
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
        assert!(runtime.state.native_transfer.schema_config.import_open);
        press(&mut runtime, "schema-diff-import-config-dialog-cancel");
        assert!(!runtime.state.native_transfer.schema_config.import_open);
        assert!(
            runtime
                .elements()
                .iter()
                .any(|node| { node.focused && node.key.as_deref() == Some(IMPORT_ACTION) })
        );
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
        let [
            AdapterJob::SaveNativeSchemaConfig {
                epoch,
                endpoints,
                config,
                destination,
            },
        ]: [AdapterJob; 1] = jobs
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
        assert!(runtime.state.native_transfer.schema_config.exported);
    }
}
