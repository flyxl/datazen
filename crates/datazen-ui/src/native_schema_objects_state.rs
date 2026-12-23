use crate::native_transfer_state::{NativeTool, NativeTransferState};
use crate::state_def::AppState;
use crate::views::schema_diff::{
    schema_diff_object_identity::{SchemaDiffObjectIdentityVm as Identity, SchemaDiffObjectKindVm},
    schema_diff_unified_objects_picker::PickerSide,
    use_schema_diff_unified_objects::{CatalogLoadState, ObjectSide, UseSchemaDiffUnifiedObjects},
};
use datazen_ui_api::{
    native_schema_deploy::{ObjectCatalog, SchemaEndpoint, SchemaEndpoints, SchemaObject},
    native_transfer::TransferCatalog,
    AdapterJob,
};

pub(crate) type ObjectSelection = (Vec<SchemaObject>, Vec<SchemaObject>);

#[derive(Default)]
pub(crate) struct SchemaObjectsForm {
    pub picker: UseSchemaDiffUnifiedObjects,
    pub error: Option<String>,
    pub kind_overrides: Vec<(PickerSide, SchemaDiffObjectKindVm)>,
    pending: Option<u64>,
    installed: Option<SchemaEndpoints>,
    restore: Option<ObjectSelection>,
}

impl SchemaObjectsForm {
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub fn clear(&mut self) {
        self.picker.clear();
        self.kind_overrides.clear();
        self.error = None;
        self.pending = None;
        self.installed = None;
        self.restore = None;
    }

    pub(crate) fn restore_import(
        previous: &Self,
        epoch: u64,
        endpoints: SchemaEndpoints,
        result: Result<(ObjectCatalog, ObjectCatalog), String>,
        selection: ObjectSelection,
    ) -> Result<Self, String> {
        let mut form = Self {
            picker: previous.picker.clone(),
            ..Self::default()
        };
        if let Some(error) = form.install(epoch, Some(endpoints), result?, Some(selection)) {
            return Err(error);
        }
        Ok(form)
    }

    fn install(
        &mut self,
        epoch: u64,
        endpoints: Option<SchemaEndpoints>,
        (source_catalog, target_catalog): (ObjectCatalog, ObjectCatalog),
        restore: Option<ObjectSelection>,
    ) -> Option<String> {
        let catalog = self.picker.on_load_answer(
            epoch,
            dialog_catalog(source_catalog),
            dialog_catalog(target_catalog),
        )?;
        self.installed = endpoints;
        let (source, target) = restore?;
        let source: Vec<_> = source.into_iter().filter_map(to_vm).collect();
        let target: Vec<_> = target.into_iter().filter_map(to_vm).collect();
        let missing = self.picker.restore_selection(&catalog, &source, &target);
        (missing.missing_source + missing.missing_target != 0).then(|| {
            format!(
                "Saved objects are missing from the selected scopes (source {}, target {}).",
                missing.missing_source, missing.missing_target,
            )
        })
    }

    pub fn selected(&self) -> ObjectSelection {
        let to_actions = |objects: Vec<Identity>| objects.into_iter().map(to_port).collect();
        (
            to_actions(self.picker.selected_source_objects()),
            to_actions(self.picker.selected_target_objects()),
        )
    }

    pub fn has_selection(&self) -> bool {
        !self.picker.selected_source_keys().is_empty()
            || !self.picker.selected_target_keys().is_empty()
    }
}

fn to_port(object: Identity) -> SchemaObject {
    SchemaObject {
        kind: object.kind.wire_str().into(),
        schema: object.schema,
        name: object.name,
        signature: object.signature,
        target_schema: object.target_schema,
        target_name: object.target_name,
    }
}

fn to_vm(object: SchemaObject) -> Option<Identity> {
    Some(Identity {
        kind: SchemaDiffObjectKindVm::from_wire_str(&object.kind)?,
        schema: object.schema,
        name: object.name,
        signature: object.signature,
        target_schema: object.target_schema,
        target_name: object.target_name,
    })
}

fn dialog_catalog(
    catalog: ObjectCatalog,
) -> (Vec<Identity>, Vec<(SchemaDiffObjectKindVm, String)>) {
    (
        catalog.objects.into_iter().filter_map(to_vm).collect(),
        catalog
            .errors
            .into_iter()
            .filter_map(|(kind, message)| {
                Some((SchemaDiffObjectKindVm::from_wire_str(&kind)?, message))
            })
            .collect(),
    )
}

impl NativeTransferState {
    pub(crate) fn schema_endpoints(&self) -> Option<SchemaEndpoints> {
        let resolve = |catalog: &TransferCatalog| SchemaEndpoint {
            explicit_scope: catalog.choice.requested_scope.is_some(),
            connection_id: catalog.choice.connection_id.clone(),
            identity: catalog.identity.clone(),
            sql_scope: catalog.sql_scope.clone(),
        };
        let source = resolve(self.source.catalog.as_ref()?);
        let target = resolve(self.target.catalog.as_ref()?);
        if source.identity == target.identity && source.sql_scope == target.sql_scope {
            return None;
        }
        Some(SchemaEndpoints { source, target })
    }

    pub(crate) fn schema_cross_dialect(&self) -> bool {
        self.schema_endpoints().is_some_and(|endpoints| {
            let engine = |endpoint: &SchemaEndpoint| {
                endpoint
                    .sql_scope
                    .as_ref()
                    .map(|scope| scope.engine.clone())
            };
            engine(&endpoints.source) != engine(&endpoints.target)
        })
    }
}

impl AppState {
    pub(crate) fn load_schema_objects(&mut self, restore: Option<ObjectSelection>, force: bool) {
        let state = &mut self.native_transfer;
        if state.tool != NativeTool::SchemaDiff
            || !self.desktop.supports_native_schema_deploy()
            || state.schema_cross_dialect()
        {
            return;
        }
        let Some(endpoints) = state.schema_endpoints() else {
            return;
        };
        let form = &mut state.schema_objects;
        if !force && (form.pending.is_some() || form.installed.as_ref() == Some(&endpoints)) {
            return;
        }
        form.error = None;
        form.restore = restore;
        let epoch = form.picker.begin_load();
        form.pending = Some(epoch);
        if !self
            .desktop
            .begin_job(AdapterJob::ReadNativeSchemaObjects { epoch, endpoints })
        {
            self.schema_objects_read(
                epoch,
                Err("Could not start the schema object catalog read.".into()),
            );
        }
    }

    pub(crate) fn schema_objects_read(
        &mut self,
        epoch: u64,
        result: Result<(ObjectCatalog, ObjectCatalog), String>,
    ) {
        if self.schema_config_waits_for_objects(epoch) {
            self.finish_schema_config_objects(result);
            return;
        }
        let state = &mut self.native_transfer;
        let endpoints = state.schema_endpoints();
        let form = &mut state.schema_objects;
        if form.pending != Some(epoch) {
            return;
        }
        form.pending = None;
        let restore = form.restore.take();
        let strict = std::mem::take(&mut state.schema_config.strict_object_restore);
        match result {
            Ok(catalogs) => {
                if let Some(error) = form.install(epoch, endpoints, catalogs, restore) {
                    if strict {
                        form.picker.select_all(ObjectSide::Source, false);
                        form.picker.select_all(ObjectSide::Target, false);
                        state.clear_schema_selection();
                        state.profiles.focus_action = Some("schema-diff-back");
                    }
                    state.profiles.error = Some(error);
                }
            }
            Err(error) => {
                form.error = Some(error);
                form.picker.clear();
                if restore.is_some() {
                    if strict {
                        state.clear_schema_selection();
                    }
                    state.profiles.focus_action = Some("native-schema-object-retry");
                }
            }
        }
    }

    pub(crate) fn toggle_schema_object(&mut self, side: ObjectSide, object: &Identity) {
        self.invalidate_schema_plan();
        self.native_transfer
            .schema_objects
            .picker
            .toggle(side, object);
        self.native_transfer.schema_error = None;
    }

    pub(crate) fn select_schema_objects(&mut self, side: ObjectSide, selected: bool) {
        self.invalidate_schema_plan();
        self.native_transfer
            .schema_objects
            .picker
            .select_all(side, selected);
        self.native_transfer.schema_error = None;
    }
}

pub(crate) fn catalog_busy(form: &SchemaObjectsForm) -> bool {
    matches!(form.picker.catalog_load_state(), CatalogLoadState::Loading)
}
