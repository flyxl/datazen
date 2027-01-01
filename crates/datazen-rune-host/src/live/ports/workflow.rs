use super::*;

/// Move the registry DTO into the UI's existing typed contract. The driver
/// and presentation crates are independent; their public JSON encodings
/// remain unchanged and are not a transport inside this process.
fn workflow_command_definition(
    definition: datazen_driver_api::DriverCommandDefinition,
) -> datazen_ui_api::DriverCommandDefinition {
    use datazen_driver_api::{CommandAccessLevel as Risk, CommandCategory as Kind};
    use datazen_ui_api::{
        CommandAccessLevel, CommandCategory, DriverCommandDefinition, DriverCommandMetadata,
        DriverSaveDialogSpec,
    };
    let metadata = definition.metadata;
    DriverCommandDefinition {
        id: definition.id,
        name: definition.name,
        description: definition.description,
        input_schema: definition.input_schema,
        output_schema: definition.output_schema,
        permissions: definition.permissions,
        metadata: DriverCommandMetadata {
            category: match metadata.category {
                Kind::Query => CommandCategory::Query,
                Kind::Mutate => CommandCategory::Mutate,
                Kind::Admin => CommandCategory::Admin,
                Kind::Observe => CommandCategory::Observe,
                Kind::PubSub => CommandCategory::PubSub,
                Kind::Stream => CommandCategory::Stream,
                Kind::Io => CommandCategory::Io,
            },
            risk: metadata.risk.map(|risk| match risk {
                Risk::Read => CommandAccessLevel::Read,
                Risk::Write => CommandAccessLevel::Write,
                Risk::HighRisk => CommandAccessLevel::HighRisk,
            }),
            workflow: metadata.workflow,
            ui: metadata.ui,
            deprecated: metadata.deprecated,
            replaced_by: metadata.replaced_by,
            requires_connection: metadata.requires_connection,
            save_dialog: metadata.save_dialog.map(|dialog| DriverSaveDialogSpec {
                file_name_field: dialog.file_name_field,
                data_base64_field: dialog.data_base64_field,
                filter_name: dialog.filter_name,
                extensions: dialog.extensions,
                result_path_field: dialog.result_path_field,
            }),
        },
    }
}

impl datazen_ui_api::ports::WorkflowPort for LiveAdapter {
    fn workflow_driver_command_definitions(
        &self,
        driver_type: &str,
    ) -> Result<Vec<datazen_ui_api::DriverCommandDefinition>, String> {
        let driver_type = driver_type.to_owned();
        let driver = self
            .sync_runtime
            .block_on(self.registry.get(&driver_type))
            .ok_or_else(|| format!("Driver '{driver_type}' is unavailable."))?;
        Ok(datazen::execution::application::command_policy::discovery_definitions(
            driver.as_ref(),
        )
        .into_iter()
        .map(workflow_command_definition)
        .collect())
    }

    fn supports_workflow_csv(&self) -> bool {
        true
    }

    #[cfg(feature = "native-sql-formatter")]
    fn workflow_format_shortcut(&self) -> Option<String> {
        self.workflow_format.as_ref()?;
        let settings = self.settings_document.try_lock().ok()?;
        live_sql_format::effective_shortcut(&settings)
    }

    #[cfg(feature = "native-sql-formatter")]
    fn begin_workflow_format(
        &mut self,
        request: datazen_ui_api::native_sql_format::WorkflowFormatRequest,
    ) -> Result<(), datazen_ui_api::native_sql_format::NativeSqlFormatError> {
        self.workflow_format
            .as_mut()
            .ok_or(datazen_ui_api::native_sql_format::NativeSqlFormatError::Unavailable)?
            .begin(request)
    }

    #[cfg(feature = "native-sql-formatter")]
    fn poll_workflow_format(
        &mut self,
        expected: datazen_ui_api::native_sql_format::WorkflowFormatGeneration,
    ) -> Option<datazen_ui_api::native_sql_format::WorkflowFormatDelivery> {
        self.workflow_format.as_mut()?.poll(expected)
    }

    #[cfg(feature = "native-sql-formatter")]
    fn cancel_workflow_format(
        &mut self,
        expected: datazen_ui_api::native_sql_format::WorkflowFormatGeneration,
    ) {
        if let Some(port) = self.workflow_format.as_mut() {
            port.cancel(expected);
        }
    }

    fn open_native_workflow_edit(
        &self,
        id: &str,
    ) -> Result<
        datazen_ui_api::native_workflow_edit::Document,
        datazen_ui_api::native_workflow_edit::Error,
    > {
        self.workflow_edit_store.native_edit_open(id)
    }

    fn preview_native_workflow_edit(
        &self,
        id: &str,
        revision: &str,
        input: datazen_ui_api::native_workflow_edit::Input,
    ) -> Result<
        datazen_ui_api::native_workflow_edit::Document,
        datazen_ui_api::native_workflow_edit::Error,
    > {
        self.workflow_edit_store
            .native_edit_preview(id, revision, input)
    }

    fn save_native_workflow_edit(
        &mut self,
        id: &str,
        revision: &str,
        input: datazen_ui_api::native_workflow_edit::Input,
    ) -> Result<(), datazen_ui_api::native_workflow_edit::Error> {
        self.workflow_edit_store
            .native_edit_save(id, revision, input)
    }

    fn preview_native_workflow_create(
        &self,
        input: datazen_ui_api::native_workflow_edit::CreateInput,
    ) -> Result<
        datazen_ui_api::native_workflow_edit::Document,
        datazen_ui_api::native_workflow_edit::Error,
    > {
        crate::dashboards::FileWorkflowStore::native_create_preview(input)
    }

    fn create_native_workflow(
        &mut self,
        input: datazen_ui_api::native_workflow_edit::CreateInput,
    ) -> Result<(), datazen_ui_api::native_workflow_edit::Error> {
        self.workflow_edit_store.native_create(input)
    }

    fn native_workflow_list(&self) -> Result<Vec<datazen_ui_api::WorkflowListItem>, String> {
        let scope = crate::dashboards::host_scope();
        let mut definitions =
            futures_executor::block_on(self.workflows.list_definitions_checked(&scope))?;
        definitions.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(definitions
            .into_iter()
            .map(|flow| datazen_ui_api::WorkflowListItem {
                id: flow.id,
                name: flow.name,
                description: flow.description,
                scheduled: flow.schedule.map(|schedule| schedule.enabled),
                variables: flow
                    .variables
                    .into_iter()
                    .map(|variable| datazen_ui_api::WorkflowVariable {
                        name: variable.name,
                        r#type: variable.var_type,
                        description: variable.description,
                        required: variable.required,
                        default: variable.default,
                    })
                    .collect(),
            })
            .collect())
    }

    fn list_native_workflow_history(
        &self,
    ) -> Result<Vec<datazen_ui_api::WorkflowRunListItem>, String> {
        self.workflow_history.list()
    }

    fn get_native_workflow_history(
        &self,
        id: &str,
    ) -> Result<Option<datazen_ui_api::WorkflowRunRecord>, String> {
        self.workflow_history.get(id)
    }

    fn supports_native_workflow_history_clear(&self) -> bool {
        true
    }

    fn clear_native_workflow_history(&mut self) -> Result<(), String> {
        self.workflow_history.clear()
    }

    fn supports_native_workflow_retention(&self) -> bool {
        true
    }

    fn retain_native_workflow_history_before(&mut self, cutoff: &str) -> Result<usize, String> {
        self.workflow_history.retain_before(cutoff)
    }

    fn delete_visible_workflow_by_id(&mut self, id: &str) -> Result<(), String> {
        let scope = crate::dashboards::host_scope();
        use datazen::workflow::domain::model::WorkflowVisibility;
        let store = self.workflows.store();
        let mut matches = store
            .list_workflows(&scope, WorkflowVisibility::User)?
            .into_iter()
            .filter(|record| record.id == id);
        let workflow = matches
            .next()
            .ok_or("The selected workflow is no longer available.")?;
        if matches.next().is_some()
            || store
                .list_workflows(&scope, WorkflowVisibility::DashboardHidden)?
                .iter()
                .any(|record| record.id == id)
        {
            return Err("Several workflow records have that ID; nothing was deleted.".into());
        }
        let refs = dashboard_rules::find_workflow_refs(
            &scope,
            self.dashboard_store.as_ref(),
            &workflow.id,
        )
        .map_err(|_| "Dashboard references could not be checked; nothing was deleted.")?;
        if let Some(reference) = refs.first() {
            return Err(format!(
                "This workflow is referenced by widget '{}' in dashboard '{}'. Remove the dashboard reference before deleting it.",
                reference.widget_title, reference.dashboard_name,
            ));
        }
        self.workflow_edit_store
            .delete_observed_workflow(&workflow)
            .map_err(|error| match error {
                datazen_ui_api::native_workflow_edit::Error::Changed => {
                    "The workflow store changed. Reopen it before deleting the workflow.".into()
                }
                _ => "The selected workflow could not be deleted.".into(),
            })
    }
}

#[cfg(test)]
mod tests;
