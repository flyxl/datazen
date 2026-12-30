use super::*;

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
        let definitions =
            datazen::execution::application::command_policy::discovery_definitions(driver.as_ref());
        let wire = serde_json::to_value(definitions)
            .map_err(|_| "Driver command definitions are unavailable.".to_owned())?;
        serde_json::from_value(wire)
            .map_err(|_| "Driver command definitions use an unsupported contract.".to_owned())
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
        let mut definitions = futures_executor::block_on(self.workflows.list_definitions(&scope));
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

    fn workflows(&self) -> Result<Vec<Workflow>, String> {
        // N13: the registry use case's user-visible definitions — the
        // dashboard's hidden workflows stay out of the user list.
        let scope = crate::dashboards::host_scope();
        let mut definitions = futures_executor::block_on(self.workflows.list_definitions(&scope));
        definitions.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(definitions
            .into_iter()
            .map(|definition| Workflow {
                name: definition.name,
                steps: definition
                    .steps
                    .iter()
                    .map(crate::dashboards::step_text)
                    .collect(),
            })
            .collect())
    }

    fn save_workflow(&mut self, name: &str, steps: &[String]) -> Result<(), String> {
        // N13: the registry use case; the UI's steps are SQL statements,
        // each one a query step of the definition.
        let name = name.trim();
        if name.is_empty() {
            return Err("a workflow needs a name".into());
        }
        let scope = crate::dashboards::host_scope();
        let existing = futures_executor::block_on(self.workflows.list_definitions(&scope));
        let id = match existing.iter().find(|definition| definition.name == name) {
            Some(definition) => definition.id.clone(),
            None => crate::dashboards::workflow_id_for(
                name,
                &existing
                    .iter()
                    .map(|definition| definition.id.clone())
                    .collect::<Vec<_>>(),
            ),
        };
        let definition = WorkflowDefinition {
            database: None,
            id,
            name: name.to_owned(),
            description: "Saved in the native UI".into(),
            version: None,
            author: None,
            variables: Vec::new(),
            connection: None,
            steps: steps
                .iter()
                .enumerate()
                .map(|(index, sql)| WorkflowStep::Query {
                    id: format!("s{}", index + 1),
                    sql: sql.clone(),
                    connection: None,
                    database: None,
                    timeout_secs: Some(60),
                    on_error: None,
                })
                .collect(),
            blocks: Vec::new(),
            output: None,
            timeout_secs: Some(60),
            error_handling: None,
            schedule: None,
            visibility: WorkflowVisibility::User,
        };
        futures_executor::block_on(self.workflows.save(&scope, &definition))
    }

    fn delete_visible_workflow(&mut self, name: &str) -> Result<(), String> {
        let scope = crate::dashboards::host_scope();
        // This native list projects a display name as the row id. Resolve it
        // against current *user-visible* records, and refuse ambiguity rather
        // than guessing or including a dashboard-owned hidden definition.
        let definitions = futures_executor::block_on(self.workflows.list_definitions(&scope));
        let mut matches = definitions.iter().filter(|entry| entry.name == name);
        let selected = matches
            .next()
            .ok_or("The selected workflow is no longer available.")?;
        if matches.next().is_some() {
            return Err("Several workflows have that name; nothing was deleted.".into());
        }
        self.delete_visible_workflow_by_id(&selected.id)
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

    fn run_workflow(&mut self, name: &str) -> Result<Vec<WorkflowStepResult>, String> {
        if self.sql_close.is_some() || self.connected_delete_closing {
            return Err("The SQL connection is disconnecting.".into());
        }
        // N13: every query step runs through the execution use case — the
        // same path the editor's statements take. A step of another kind
        // reports itself as not wired; a step's failure does not stop the
        // steps that follow (the results list is the report).
        //
        // E3: the UI's workflow run goes through the job channel
        // (`RunWorkflow`), so this synchronous form is the direct-call
        // fallback only — unreachable from the UI — and the one reason
        // `sync_runtime` still exists.
        let scope = crate::dashboards::host_scope();
        let definition = futures_executor::block_on(self.workflows.list_definitions(&scope))
            .into_iter()
            .find(|definition| definition.name == name)
            .ok_or_else(|| format!("no workflow {name}"))?;
        let mut results = Vec::new();
        for step in &definition.steps {
            match step {
                WorkflowStep::Query { sql, .. } => {
                    let result = self.sync_runtime.block_on(run_query(
                        &self.runtime,
                        &self.backend,
                        &self.profiles,
                        &self.session,
                        sql,
                        None,
                    ));
                    results.push(match result {
                        Ok(page) => WorkflowStepResult {
                            step: sql.clone(),
                            ok: true,
                            summary: format!("ok: {} rows", page.total_rows),
                        },
                        Err(error) => WorkflowStepResult {
                            step: sql.clone(),
                            ok: false,
                            summary: error,
                        },
                    });
                }
                other => results.push(WorkflowStepResult {
                    step: crate::dashboards::step_text(other),
                    ok: false,
                    summary: "this step kind is not wired in the native host yet".into(),
                }),
            }
        }
        Ok(results)
    }
}
