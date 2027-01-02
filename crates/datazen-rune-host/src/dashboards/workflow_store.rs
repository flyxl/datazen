//! File-backed workflow repository and the checked stock Add registry.

use super::*;

impl FileWorkflowStore {
    pub fn open(path: &Path) -> Result<Self, String> {
        let records = match std::fs::read_to_string(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(format!("read {}: {error}", path.display())),
            Ok(text) if text.trim().is_empty() => Vec::new(),
            Ok(text) => serde_json::from_str(&text)
                .map_err(|error| format!("parse {}: {error}", path.display()))?,
        };
        Ok(Self {
            path: path.to_owned(),
            edit_root: path
                .parent()
                .and_then(|parent| std::fs::canonicalize(parent).ok()),
            state: Arc::new(Mutex::new(records)),
            strict_stock_append: false,
        })
    }

    /// A stock Add shares the same cache and lock, but checks duplicate JSON keys.
    pub(crate) fn stock_add_registry(&self) -> WorkflowRegistry {
        let mut store = self.clone();
        store.strict_stock_append = true;
        WorkflowRegistry::new(Arc::new(store), Vec::new())
    }

    fn persist(&self, records: &[WorkflowDefinitionRecord]) -> Result<(), String> {
        let text = serde_json::to_string_pretty(records)
            .map_err(|error| format!("serialize the workflows: {error}"))?;
        let temp = self.path.with_extension("json.tmp");
        std::fs::write(&temp, text).map_err(|error| error.to_string())?;
        std::fs::rename(&temp, &self.path).map_err(|error| error.to_string())
    }
}

#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
impl FileWorkflowStore {
    pub(crate) fn verified_captured_query_recipe(
        &self,
        anchor: &crate::startup_diagnostics_consent::ProfileAnchor,
        data: &Path,
        id: &str,
    ) -> Option<(WorkflowDefinition, [u8; 32])> {
        let cached = self.get_workflow(&host_scope(), id).ok()??;
        let saved =
            workflow_observation::observe_hidden_dashboard_workflow(anchor, data, &cached).ok()?;
        let definition =
            datazen::workflow::domain::repository::decode_definition(&saved.record.definition_yaml)
                .ok()?;
        (definition.id == id && definition.visibility == WorkflowVisibility::DashboardHidden)
            .then_some((definition, saved.content_revision))
    }
}

impl WorkflowDefinitionRepository for FileWorkflowStore {
    fn get_workflow(
        &self,
        _scope: &OrganizationScope,
        id: &str,
    ) -> Result<Option<WorkflowDefinitionRecord>, String> {
        let records = self.state.lock().expect("the workflow store lock");
        Ok(records.iter().find(|record| record.id == id).cloned())
    }

    fn list_workflows(
        &self,
        _scope: &OrganizationScope,
        visibility: WorkflowVisibility,
    ) -> Result<Vec<WorkflowDefinitionRecord>, String> {
        let records = self.state.lock().expect("the workflow store lock");
        Ok(records
            .iter()
            .filter(|record| record.visibility == visibility)
            .cloned()
            .collect())
    }

    fn upsert_workflow(
        &self,
        _scope: &OrganizationScope,
        record: &WorkflowDefinitionRecord,
    ) -> Result<(), String> {
        let mut records = self
            .state
            .lock()
            .map_err(|_| "The workflow store is unavailable.")?;
        // A Dashboard SQL Save creates one fresh hidden recipe. Do not rewrite
        // the entire cached workflows.json (or use its legacy fixed .tmp path)
        // just to append this one row. Existing workflow updates are unchanged.
        if record.visibility == WorkflowVisibility::DashboardHidden
            && !records.iter().any(|existing| existing.id == record.id)
        {
            return self
                .append_new_record(&mut records, record.clone(), self.strict_stock_append)
                .map_err(|_| "The workflow store changed or is unavailable.".to_owned());
        }
        let mut candidate = records.clone();
        match candidate
            .iter_mut()
            .find(|existing| existing.id == record.id)
        {
            Some(existing) => *existing = record.clone(),
            None => candidate.push(record.clone()),
        }
        self.persist(&candidate)?;
        *records = candidate;
        Ok(())
    }

    fn delete_workflow(&self, _scope: &OrganizationScope, id: &str) -> Result<(), String> {
        let mut records = self.state.lock().expect("the workflow store lock");
        if !records.iter().any(|record| record.id == id) {
            return Ok(());
        }
        let updated = records
            .iter()
            .filter(|record| record.id != id)
            .cloned()
            .collect::<Vec<_>>();
        self.persist(&updated)?;
        *records = updated;
        Ok(())
    }
}
