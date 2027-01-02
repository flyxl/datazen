//! Bind an exact visible Workflow or historical capture to a native Dashboard.

use super::*;

impl FileDashboardStore {
    pub(crate) fn has_exact_capture(
        &self,
        board_id: &str,
        widget_id: &str,
        workflow_id: &str,
        run_id: &str,
    ) -> Result<bool, NativeDashboardCatalogError> {
        let current = self
            .state
            .lock()
            .map_err(|_| NativeDashboardCatalogError::Unavailable)?;
        if !self.known_board_shape || !Self::catalog_is_valid(&current) {
            return Err(NativeDashboardCatalogError::InvalidCatalog);
        }
        Ok(current.workflow_captures.iter().any(|capture| {
            capture.board_id == board_id
                && capture.widget_id == widget_id
                && capture.workflow_id == workflow_id
                && capture.run_id == run_id
        }))
    }

    pub(crate) fn bind_visible_workflow(
        &self,
        registry: &dyn WorkflowDefinitionRepository,
        target: NativeWorkflowDashboardTarget,
        workflow_id: &str,
        run_id: Option<&str>,
    ) -> Result<NativeWorkflowDashboardBinding, NativeWorkflowDashboardBindError> {
        use NativeWorkflowDashboardBindError as Error;
        if !self.known_board_shape {
            return Err(Error::InvalidCatalog);
        }
        let mut current = self.state.lock().map_err(|_| Error::PersistFailed)?;
        if !Self::catalog_is_valid(&current) {
            return Err(Error::InvalidCatalog);
        }
        let workflow = registry
            .get_workflow(&host_scope(), workflow_id)
            .map_err(|_| Error::WorkflowStoreUnavailable)?
            .filter(|record| record.id == workflow_id)
            .ok_or(Error::WorkflowNotFound)?;
        if workflow.visibility != WorkflowVisibility::User {
            return Err(Error::WorkflowNotVisible);
        }
        let mut candidate = current.clone();
        let board = match target {
            NativeWorkflowDashboardTarget::Existing { id } => {
                let record = candidate
                    .dashboards
                    .iter()
                    .find(|row| row.id == id)
                    .ok_or(Error::BoardNotFound)?;
                let mut rows: Vec<_> = candidate
                    .widgets
                    .iter()
                    .filter(|row| row.dashboard_id == id)
                    .collect();
                rows.sort_by_key(|row| row.sort_order);
                let widgets = rows
                    .into_iter()
                    .map(dashboard_rules::widget_from_record)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| Error::InvalidCatalog)?;
                dashboard_rules::dashboard_from_record(record, widgets)
            }
            NativeWorkflowDashboardTarget::New { name } => {
                let name = name.trim();
                if name.is_empty() {
                    return Err(Error::InvalidBoardName);
                }
                let id = uuid::Uuid::new_v4().to_string();
                if candidate.dashboards.iter().any(|row| row.id == id) {
                    return Err(Error::CatalogChanged);
                }
                let board = empty_dashboard(&id, name);
                candidate
                    .dashboards
                    .push(dashboard_rules::dashboard_to_record(&board));
                board
            }
        };
        if board
            .widgets
            .iter()
            .any(|widget| widget.layout.y.checked_add(widget.layout.h).is_none())
        {
            return Err(Error::InvalidCatalog);
        }
        let widget =
            visible_workflow_widget(&board, workflow_id, workflow.name, ViewMode::Table, None);
        if candidate.widgets.iter().any(|row| row.id == widget.id) {
            return Err(Error::CatalogChanged);
        }
        let order = candidate
            .widgets
            .iter()
            .filter(|row| row.dashboard_id == board.id)
            .map(|row| row.sort_order)
            .max()
            .map_or(Some(0), |last| last.checked_add(1))
            .ok_or(Error::InvalidCatalog)?;
        let row = candidate
            .dashboards
            .iter_mut()
            .find(|row| row.id == board.id)
            .ok_or(Error::CatalogChanged)?;
        row.updated_at = chrono::Utc::now().to_rfc3339();
        candidate
            .widgets
            .push(dashboard_rules::widget_to_record(&widget, &board.id, order));
        if let Some(run_id) = run_id {
            candidate.workflow_captures.push(DashboardWorkflowCapture {
                board_id: board.id.clone(),
                widget_id: widget.id.clone(),
                workflow_id: workflow_id.to_owned(),
                run_id: run_id.to_owned(),
            });
        }
        if !Self::catalog_is_valid(&candidate) {
            return Err(Error::InvalidCatalog);
        }
        self.publish_workflow_binding(&current, &candidate)?;
        *current = candidate;
        Ok(NativeWorkflowDashboardBinding {
            board: NativeDashboardBoard {
                id: board.id,
                name: board.name,
            },
            widget_id: widget.id,
        })
    }

    /// Publish both rows (including a newly created board) at once. Refuse a
    /// changed or unrecognized document instead of overwriting it from cache.
    /// The state lock serializes this process; this is not an OS file lock.
    pub(super) fn publish_workflow_binding(
        &self,
        before: &DashboardDocument,
        after: &DashboardDocument,
    ) -> Result<(), NativeWorkflowDashboardBindError> {
        use NativeWorkflowDashboardBindError as Error;
        let writer = writer_gate::Gate::acquire(&self.path).map_err(|_| Error::PersistFailed)?;
        let checked = |path: &Path| -> Result<Option<(Vec<u8>, std::fs::Permissions)>, Error> {
            match std::fs::symlink_metadata(path) {
                Ok(meta) if meta.is_file() => {
                    let permissions = meta.permissions();
                    if permissions.readonly()
                        || std::fs::OpenOptions::new().write(true).open(path).is_err()
                    {
                        return Err(Error::PersistFailed);
                    }
                    Ok(Some((
                        std::fs::read(path).map_err(|_| Error::PersistFailed)?,
                        permissions,
                    )))
                }
                Ok(_) => Err(Error::InvalidCatalog),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(_) => Err(Error::PersistFailed),
            }
        };
        let original = checked(&self.path)?;
        let was_empty = before.dashboards.is_empty() && before.widgets.is_empty();
        match &original {
            None if was_empty => {}
            Some((raw, _))
                if was_empty
                    && std::str::from_utf8(raw)
                        .is_ok_and(|text| known_dashboard_document(text, true)) => {}
            Some((raw, _)) => {
                let snapshot = serde_json::to_value(before).map_err(|_| Error::InvalidCatalog)?;
                let crate::strict_json::UniqueJson(disk) =
                    serde_json::from_slice(raw).map_err(|_| Error::InvalidCatalog)?;
                if disk != snapshot {
                    return Err(Error::CatalogChanged);
                }
            }
            None => return Err(Error::CatalogChanged),
        }
        if !Self::catalog_is_valid(after) {
            return Err(Error::InvalidCatalog);
        }
        let parent = self
            .path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut stage = tempfile::Builder::new()
            .prefix(".dashboard-bind-")
            .tempfile_in(parent)
            .map_err(|_| Error::PersistFailed)?;
        let data = serde_json::to_vec_pretty(after).map_err(|_| Error::PersistFailed)?;
        stage.write_all(&data).map_err(|_| Error::PersistFailed)?;
        if let Some((_, permissions)) = &original {
            stage
                .as_file()
                .set_permissions(permissions.clone())
                .map_err(|_| Error::PersistFailed)?;
        }
        stage
            .as_file_mut()
            .sync_all()
            .map_err(|_| Error::PersistFailed)?;
        if checked(&self.path)?.as_ref().map(|(bytes, _)| bytes)
            != original.as_ref().map(|(bytes, _)| bytes)
        {
            return Err(Error::CatalogChanged);
        }
        writer
            .verify(&self.path)
            .map_err(|_| Error::PersistFailed)?;
        let result = if original.is_some() {
            stage.persist(&self.path)
        } else {
            stage.persist_noclobber(&self.path)
        };
        result.map(|_| ()).map_err(|_| Error::PersistFailed)
    }
}
