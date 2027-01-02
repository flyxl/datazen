//! File-backed implementation of the Core Dashboard repository contract.

use super::*;

impl DashboardRepository for FileDashboardStore {
    fn list_dashboard_rows(
        &self,
        _scope: &OrganizationScope,
    ) -> Result<Vec<DashboardRecord>, DashboardRepositoryError> {
        let document = self.state.lock().expect("the dashboard store lock");
        Ok(document.dashboards.clone())
    }

    fn dashboard_row(
        &self,
        _scope: &OrganizationScope,
        id: &str,
    ) -> Result<DashboardRecord, DashboardRepositoryError> {
        let document = self.state.lock().expect("the dashboard store lock");
        document
            .dashboards
            .iter()
            .find(|record| record.id == id)
            .cloned()
            .ok_or_else(|| DashboardRepositoryError::NotFound(id.to_owned()))
    }

    fn upsert_dashboard_row(
        &self,
        _scope: &OrganizationScope,
        row: &DashboardRecord,
    ) -> Result<(), DashboardRepositoryError> {
        let mut current = self.state.lock().expect("the dashboard store lock");
        let mut document = current.clone();
        match document
            .dashboards
            .iter_mut()
            .find(|existing| existing.id == row.id)
        {
            Some(existing) => *existing = row.clone(),
            None => document.dashboards.push(row.clone()),
        }
        self.persist(&current, &document)?;
        *current = document;
        Ok(())
    }

    fn delete_dashboard_row(
        &self,
        _scope: &OrganizationScope,
        id: &str,
    ) -> Result<(), DashboardRepositoryError> {
        let mut current = self.state.lock().expect("the dashboard store lock");
        let mut document = current.clone();
        document.remove_board(id);
        self.persist(&current, &document)?;
        *current = document;
        Ok(())
    }

    fn set_dashboard_refresh_paused(
        &self,
        _scope: &OrganizationScope,
        id: &str,
        paused: bool,
    ) -> Result<(), DashboardRepositoryError> {
        let mut current = self.state.lock().expect("the dashboard store lock");
        let mut document = current.clone();
        let record = document
            .dashboards
            .iter_mut()
            .find(|record| record.id == id)
            .ok_or_else(|| DashboardRepositoryError::NotFound(id.to_owned()))?;
        record.refresh_paused = paused;
        self.persist(&current, &document)?;
        *current = document;
        Ok(())
    }

    fn list_widget_rows(
        &self,
        _scope: &OrganizationScope,
        dashboard_id: &str,
    ) -> Result<Vec<WidgetRecord>, DashboardRepositoryError> {
        let document = self.state.lock().expect("the dashboard store lock");
        let mut widgets: Vec<WidgetRecord> = document
            .widgets
            .iter()
            .filter(|widget| widget.dashboard_id == dashboard_id)
            .cloned()
            .collect();
        // The stored order is the display order (the domain's save writes
        // `sort_order` as the widget's position).
        widgets.sort_by_key(|widget| widget.sort_order);
        Ok(widgets)
    }

    fn widget_row(
        &self,
        _scope: &OrganizationScope,
        id: &str,
    ) -> Result<WidgetRecord, DashboardRepositoryError> {
        let document = self.state.lock().expect("the dashboard store lock");
        document
            .widgets
            .iter()
            .find(|widget| widget.id == id)
            .cloned()
            .ok_or_else(|| DashboardRepositoryError::NotFound(id.to_owned()))
    }

    fn upsert_widget_row(
        &self,
        _scope: &OrganizationScope,
        row: &WidgetRecord,
    ) -> Result<(), DashboardRepositoryError> {
        let mut current = self.state.lock().expect("the dashboard store lock");
        let mut document = current.clone();
        match document
            .widgets
            .iter_mut()
            .find(|existing| existing.id == row.id)
        {
            Some(existing) => *existing = row.clone(),
            None => document.widgets.push(row.clone()),
        }
        document.workflow_captures.retain(|link| {
            link.widget_id != row.id
                || (link.board_id == row.dashboard_id
                    && link.workflow_id == row.workflow_id
                    && row.view_mode == "table")
        });
        document.query_captures.retain(|link| {
            link.widget_id != row.id
                || (link.board_id == row.dashboard_id
                    && link.workflow_id == row.workflow_id
                    && row.view_mode == "chart")
        });
        self.persist(&current, &document)?;
        *current = document;
        Ok(())
    }

    fn delete_widget_row(
        &self,
        _scope: &OrganizationScope,
        id: &str,
    ) -> Result<(), DashboardRepositoryError> {
        let mut current = self.state.lock().expect("the dashboard store lock");
        let mut document = current.clone();
        document.remove_widget(id);
        self.persist(&current, &document)?;
        *current = document;
        Ok(())
    }

    fn find_workflow_refs(
        &self,
        _scope: &OrganizationScope,
        workflow_id: &str,
    ) -> Result<Vec<DashboardWorkflowRef>, DashboardRepositoryError> {
        let document = self.state.lock().expect("the dashboard store lock");
        let refs = document
            .widgets
            .iter()
            .filter(|widget| widget.workflow_id == workflow_id)
            .filter_map(|widget| {
                let dashboard_name = document
                    .dashboards
                    .iter()
                    .find(|dashboard| dashboard.id == widget.dashboard_id)
                    .map(|dashboard| dashboard.name.clone())?;
                Some(DashboardWorkflowRef {
                    workflow_id: widget.workflow_id.clone(),
                    dashboard_id: widget.dashboard_id.clone(),
                    widget_id: widget.id.clone(),
                    dashboard_name,
                    widget_title: widget.title.clone(),
                })
            })
            .collect();
        Ok(refs)
    }
}
