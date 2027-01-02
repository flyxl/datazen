//! The host projection, lifecycle and editing actions for exact Dashboard boards.

use super::*;

impl FileDashboardStore {
    /// Cache-only read for the native route. An unknown or inconsistent
    /// document must not be surfaced as a newly empty workspace.
    pub(crate) fn native_board(
        &self,
    ) -> Result<Option<datazen_ui_api::NativeDashboardBoard>, String> {
        if !self.known_board_shape {
            return Err(UNSUPPORTED_BOARDS.into());
        }
        let current = self
            .state
            .lock()
            .map_err(|_| DASHBOARD_UNAVAILABLE.to_owned())?;
        Self::native_board_in(&current)
    }

    pub(super) fn native_board_in(
        document: &DashboardDocument,
    ) -> Result<Option<datazen_ui_api::NativeDashboardBoard>, String> {
        match document.dashboards.as_slice() {
            [] if document.widgets.is_empty() => Ok(None),
            [row]
                if row.id == DEFAULT_DASHBOARD_ID
                    && !row.name.trim().is_empty()
                    && document
                        .widgets
                        .iter()
                        .all(|widget| widget.dashboard_id == row.id) =>
            {
                Ok(Some(datazen_ui_api::NativeDashboardBoard {
                    id: row.id.clone(),
                    name: row.name.clone(),
                }))
            }
            _ => Err(UNSUPPORTED_BOARDS.into()),
        }
    }

    /// A separate, read-only projection of the dashboard repository records.
    /// Validate one snapshot under its lock: using the widget creation host's
    /// dashboard resolver here would create a board on a miss.
    pub(crate) fn list_native_dashboard_boards(
        &self,
    ) -> Result<Vec<NativeDashboardBoard>, NativeDashboardCatalogError> {
        if !self.known_board_shape {
            return Err(NativeDashboardCatalogError::InvalidCatalog);
        }
        let current = self
            .state
            .lock()
            .map_err(|_| NativeDashboardCatalogError::Unavailable)?;
        if !Self::catalog_is_valid(&current) {
            return Err(NativeDashboardCatalogError::InvalidCatalog);
        }
        Ok(current
            .dashboards
            .iter()
            .map(|row| NativeDashboardBoard {
                id: row.id.clone(),
                name: row.name.clone(),
            })
            .collect())
    }

    pub(crate) fn resolve_native_dashboard_board(
        &self,
        id: &str,
    ) -> Result<Option<NativeDashboardBoard>, NativeDashboardCatalogError> {
        Ok(self
            .list_native_dashboard_boards()?
            .into_iter()
            .find(|board| board.id == id))
    }

    pub(crate) fn read_native_dashboard(
        &self,
        registry: &dyn WorkflowDefinitionRepository,
        id: &str,
    ) -> Result<Option<NativeDashboardReadback>, NativeDashboardCatalogError> {
        use NativeDashboardCatalogError as Error;
        if !self.known_board_shape {
            return Err(Error::InvalidCatalog);
        }
        // Only persisted board and widget rows belong to one registry
        // snapshot. Release its lock before touching the workflow registry.
        let (board, mut widgets, captures, query_widgets, pending_widgets) = {
            let current = self.state.lock().map_err(|_| Error::Unavailable)?;
            if !Self::catalog_is_valid(&current) {
                return Err(Error::InvalidCatalog);
            }
            let Some(board) = current.dashboards.iter().find(|row| row.id == id) else {
                return Ok(None);
            };
            let widgets = current
                .widgets
                .iter()
                .filter(|row| row.dashboard_id == id)
                .cloned()
                .collect::<Vec<_>>();
            let captures = current
                .workflow_captures
                .iter()
                .filter(|capture| capture.board_id == id)
                .map(|capture| (capture.widget_id.clone(), capture.run_id.clone()))
                .collect::<std::collections::HashMap<_, _>>();
            let query_widgets = current
                .query_captures
                .iter()
                .filter(|capture| capture.board_id == id)
                .map(|capture| capture.widget_id.clone())
                .collect::<HashSet<_>>();
            let pending_widgets = current
                .pending_query_reports
                .iter()
                .filter(|recipe| recipe.board_id == id)
                .map(|recipe| recipe.widget_id.clone())
                .collect::<HashSet<_>>();
            (
                NativeDashboardBoard {
                    id: board.id.clone(),
                    name: board.name.clone(),
                },
                widgets,
                captures,
                query_widgets,
                pending_widgets,
            )
        };
        widgets.sort_by_key(|row| row.sort_order);
        let mut native_ids = std::collections::HashMap::new();
        for row in &widgets {
            *native_ids.entry(widget_ui_id(&row.id)).or_insert(0) += 1;
        }
        let widgets = widgets
            .into_iter()
            .map(|row| {
                if pending_widgets.contains(&row.id) {
                    return Ok(NativeDashboardWidgetIdentity {
                        id: row.id,
                        title: row.title,
                        workflow_id: row.workflow_id,
                        source: NativeDashboardWidgetSource::PendingQueryReport,
                        captured_run_id: None,
                        layout: datazen_ui_api::native_dashboard_layout::WidgetLayout {
                            x: row.layout_x,
                            y: row.layout_y,
                            w: row.layout_w,
                            h: row.layout_h,
                        },
                    });
                }
                let record = registry
                    .get_workflow(&host_scope(), &row.workflow_id)
                    .map_err(|_| Error::Unavailable)?;
                #[cfg(all(
                    target_os = "linux",
                    feature = "native-workflow-widget-run",
                    feature = "native-legacy-dashboard-report"
                ))]
                let scalar_chart = record
                    .as_ref()
                    .filter(|r| {
                        r.id == row.workflow_id
                            && id == DEFAULT_DASHBOARD_ID
                            && !captures.contains_key(&row.id)
                            && !query_widgets.contains(&row.id)
                    })
                    .and_then(|r| workflow_observation::scalar_chart_source(&row, r));
                let source = match record {
                    None => NativeDashboardWidgetSource::MissingWorkflow,
                    Some(record) if record.id != row.workflow_id => {
                        return Err(Error::InvalidCatalog);
                    }
                    Some(record)
                        if record.visibility == WorkflowVisibility::User
                            && row.view_mode == "table" =>
                    {
                        NativeDashboardWidgetSource::SavedWorkflowTable
                    }
                    Some(record)
                        if record.visibility == WorkflowVisibility::DashboardHidden
                            && query_widgets.contains(&row.id) =>
                    {
                        NativeDashboardWidgetSource::RetainedQueryChart
                    }
                    Some(record)
                        if row.view_mode == "table"
                            && row.enabled
                            && row.refresh_mode == "manual"
                            && row.refresh_sec.is_none()
                            && !captures.contains_key(&row.id)
                            && stock_sql_add::is_generated_sql_recipe(&row, &record) =>
                    {
                        NativeDashboardWidgetSource::IdleSqlTable
                    }
                    #[cfg(all(
                        target_os = "linux",
                        feature = "native-workflow-widget-run",
                        feature = "native-legacy-dashboard-report"
                    ))]
                    Some(_) if scalar_chart.is_some() => scalar_chart.unwrap(),
                    Some(record)
                        if record.visibility == WorkflowVisibility::DashboardHidden
                            && row.view_mode == "chart"
                            && (id == DEFAULT_DASHBOARD_ID
                                || stock_sql_add::is_generated_sql_recipe(&row, &record))
                            && uuid::Uuid::parse_str(&row.id).is_ok()
                            && native_ids.get(&widget_ui_id(&row.id)) == Some(&1) =>
                    {
                        NativeDashboardWidgetSource::LegacyDefaultChart {
                            native_id: widget_ui_id(&row.id),
                        }
                    }
                    Some(_) => NativeDashboardWidgetSource::UnsupportedWidget,
                };
                let captured_run_id = captures.get(&row.id).cloned();
                Ok(NativeDashboardWidgetIdentity {
                    id: row.id,
                    title: row.title,
                    workflow_id: row.workflow_id,
                    source,
                    captured_run_id,
                    layout: datazen_ui_api::native_dashboard_layout::WidgetLayout {
                        x: row.layout_x,
                        y: row.layout_y,
                        w: row.layout_w,
                        h: row.layout_h,
                    },
                })
            })
            .collect::<Result<_, _>>()?;
        Ok(Some(NativeDashboardReadback { board, widgets }))
    }

    pub(crate) fn set_native_dashboard_layout(
        &self,
        request: datazen_ui_api::native_dashboard_layout::Request,
    ) -> Result<(), datazen_ui_api::native_dashboard_layout::Error> {
        use datazen_ui_api::native_dashboard_layout::{validate, Error, Placement};

        if !self.known_board_shape {
            return Err(Error::InvalidCatalog);
        }
        let mut current = self.state.lock().map_err(|_| Error::Unavailable)?;
        if !Self::catalog_is_valid(&current) {
            return Err(Error::InvalidCatalog);
        }
        let board = current
            .dashboards
            .iter()
            .find(|board| board.id == request.board_id)
            .ok_or(Error::BoardNotFound)?;
        let columns = board.layout_cols;
        if !validate(&request.placements, columns) {
            return Err(Error::InvalidLayout);
        }

        let mut rows = current
            .widgets
            .iter()
            .filter(|widget| widget.dashboard_id == request.board_id)
            .map(|widget| Placement {
                widget_id: widget.id.clone(),
                layout: datazen_ui_api::native_dashboard_layout::WidgetLayout {
                    x: widget.layout_x,
                    y: widget.layout_y,
                    w: widget.layout_w,
                    h: widget.layout_h,
                },
            })
            .collect::<Vec<_>>();
        rows.sort_by(|left, right| left.widget_id.cmp(&right.widget_id));

        let mut expected = request.expected.clone();
        expected.sort_by(|left, right| left.widget_id.cmp(&right.widget_id));
        let mut placements = request.placements.clone();
        placements.sort_by(|left, right| left.widget_id.cmp(&right.widget_id));
        if rows != expected
            || rows.len() != placements.len()
            || rows
                .iter()
                .zip(&placements)
                .any(|(before, after)| before.widget_id != after.widget_id)
        {
            return Err(Error::Stale);
        }

        let mut document = current.clone();
        for placement in &placements {
            let widget = document
                .widgets
                .iter_mut()
                .find(|widget| {
                    widget.dashboard_id == request.board_id && widget.id == placement.widget_id
                })
                .ok_or(Error::Stale)?;
            widget.layout_x = placement.layout.x;
            widget.layout_y = placement.layout.y;
            widget.layout_w = placement.layout.w;
            widget.layout_h = placement.layout.h;
            widget.updated_at = chrono::Utc::now().to_rfc3339();
        }

        let mut order = placements;
        order.sort_by(|left, right| {
            (left.layout.y, left.layout.x, &left.widget_id).cmp(&(
                right.layout.y,
                right.layout.x,
                &right.widget_id,
            ))
        });
        for (index, placement) in order.into_iter().enumerate() {
            let widget = document
                .widgets
                .iter_mut()
                .find(|widget| {
                    widget.dashboard_id == request.board_id && widget.id == placement.widget_id
                })
                .ok_or(Error::Stale)?;
            widget.sort_order = i32::try_from(index).map_err(|_| Error::InvalidLayout)?;
        }

        self.persist(&current, &document)
            .map_err(|_| Error::PersistFailed)?;
        *current = document;
        Ok(())
    }

    pub(crate) fn supports_native_board_rename(&self) -> bool {
        self.known_board_shape
            && self.state.lock().is_ok_and(|document| {
                !document.dashboards.is_empty() && Self::catalog_is_valid(&document)
            })
    }

    pub(crate) fn rename_native_board(
        &self,
        request: datazen_ui_api::native_dashboard_board_rename::Request,
    ) -> Result<
        datazen_ui_api::native_dashboard_board_rename::Outcome,
        datazen_ui_api::native_dashboard_board_rename::Error,
    > {
        use datazen_ui_api::native_dashboard_board_rename::{Error, Outcome, MAX_NAME_BYTES};

        let name = request.name.trim();
        if request.name.len() > MAX_NAME_BYTES
            || name.is_empty()
            || request.name.chars().any(char::is_control)
        {
            return Err(Error::InvalidName);
        }
        if !self.known_board_shape {
            return Err(Error::InvalidCatalog);
        }
        let mut current = self.state.lock().map_err(|_| Error::Unavailable)?;
        if !Self::catalog_is_valid(&current) {
            return Err(Error::InvalidCatalog);
        }
        let Some(index) = current
            .dashboards
            .iter()
            .position(|row| row.id == request.expected.id && row.name == request.expected.name)
        else {
            return Err(Error::CatalogChanged);
        };
        let changed = name != request.expected.name;
        let (original, raw, metadata) = self.rename_disk_snapshot(changed)?;
        let mut disk = Self::verified_rename_document(&raw, &current)?;
        if !changed {
            return Ok(Outcome::Unchanged(request.expected));
        }

        let mut candidate = current.clone();
        let row = &mut candidate.dashboards[index];
        row.name = name.to_owned();
        row.updated_at = chrono::Utc::now().to_rfc3339();
        let identity = NativeDashboardBoard {
            id: row.id.clone(),
            name: row.name.clone(),
        };
        let raw_row = disk
            .get_mut("dashboards")
            .and_then(serde_json::Value::as_array_mut)
            .and_then(|rows| rows.get_mut(index))
            .and_then(serde_json::Value::as_object_mut)
            .ok_or(Error::InvalidCatalog)?;
        if raw_row.get("id").and_then(serde_json::Value::as_str)
            != Some(request.expected.id.as_str())
            || raw_row.get("name").and_then(serde_json::Value::as_str)
                != Some(request.expected.name.as_str())
        {
            return Err(Error::CatalogChanged);
        }
        raw_row.insert("name".into(), row.name.clone().into());
        raw_row.insert("updatedAt".into(), row.updated_at.clone().into());
        self.publish_renamed_document(&original, &raw, &metadata, &disk)?;
        *current = candidate;
        Ok(Outcome::Renamed(identity))
    }

    pub(crate) fn supports_native_board_creation(&self) -> bool {
        self.known_board_shape
            && self.state.lock().is_ok_and(|current| {
                !current.dashboards.is_empty() && Self::catalog_is_valid(&current)
            })
    }

    pub(crate) fn create_native_board(
        &self,
        request: datazen_ui_api::native_dashboard_board_create::Request,
    ) -> Result<NativeDashboardBoard, datazen_ui_api::native_dashboard_board_create::Error> {
        self.create_native_board_using(request, || uuid::Uuid::new_v4().to_string())
    }

    fn create_native_board_using(
        &self,
        request: datazen_ui_api::native_dashboard_board_create::Request,
        new_id: impl FnOnce() -> String,
    ) -> Result<NativeDashboardBoard, datazen_ui_api::native_dashboard_board_create::Error> {
        use datazen_ui_api::native_dashboard_board_create::{Error, MAX_NAME_BYTES};

        let name = request.name.trim();
        if request.name.len() > MAX_NAME_BYTES
            || name.is_empty()
            || request.name.chars().any(char::is_control)
        {
            return Err(Error::InvalidName);
        }
        if !self.known_board_shape {
            return Err(Error::InvalidCatalog);
        }
        let mut current = self.state.lock().map_err(|_| Error::Unavailable)?;
        if !Self::catalog_is_valid(&current) {
            return Err(Error::InvalidCatalog);
        }
        // The selected persisted board is the authority for creating another
        // empty panel. The first board still uses its separate explicit flow.
        if current.dashboards.is_empty() {
            return Err(Error::Unavailable);
        }
        if !current
            .dashboards
            .iter()
            .any(|row| row.id == request.expected.id && row.name == request.expected.name)
        {
            return Err(Error::CatalogChanged);
        }

        let id = new_id();
        if id == DEFAULT_DASHBOARD_ID
            || uuid::Uuid::parse_str(&id).is_err()
            || current.dashboards.iter().any(|row| row.id == id)
        {
            return Err(Error::CatalogChanged);
        }
        let board = dashboard_rules::dashboard_to_record(&empty_dashboard(&id, name));
        let identity = NativeDashboardBoard {
            id,
            name: board.name.clone(),
        };
        let mut candidate = current.clone();
        candidate.dashboards.push(board);
        // Same guarded document publisher as real workflow binding; operating
        // under this store mutex is not a cross-process compare-and-swap.
        self.publish_workflow_binding(&current, &candidate)
            .map_err(|error| match error {
                NativeWorkflowDashboardBindError::CatalogChanged => Error::CatalogChanged,
                NativeWorkflowDashboardBindError::InvalidCatalog => Error::InvalidCatalog,
                _ => Error::PersistFailed,
            })?;
        *current = candidate;
        Ok(identity)
    }

    pub(crate) fn legacy_native_report_board(
        &self,
        registry: &dyn WorkflowDefinitionRepository,
    ) -> Result<Option<NativeDashboardBoard>, datazen_ui_api::native_dashboard_board_create::Error>
    {
        use datazen_ui_api::native_dashboard_board_create::Error;
        let readback = self
            .read_native_dashboard(registry, DEFAULT_DASHBOARD_ID)
            .map_err(|error| match error {
                NativeDashboardCatalogError::InvalidCatalog => Error::InvalidCatalog,
                _ => Error::Unavailable,
            })?;
        Ok(readback.and_then(|readback| {
            readback
                .widgets
                .iter()
                .all(|widget| {
                    matches!(
                        widget.source,
                        NativeDashboardWidgetSource::LegacyDefaultChart { .. }
                    )
                })
                .then_some(readback.board)
        }))
    }

    pub(crate) fn create_first_board(
        &self,
        name: &str,
    ) -> Result<datazen_ui_api::NativeDashboardBoard, String> {
        self.create_first_board_using(name, Self::publish_first_board)
    }

    fn create_first_board_using(
        &self,
        name: &str,
        publish: impl FnOnce(&Self, &DashboardDocument) -> io::Result<()>,
    ) -> Result<datazen_ui_api::NativeDashboardBoard, String> {
        if !self.known_board_shape {
            return Err(UNSUPPORTED_BOARDS.into());
        }
        let mut current = self
            .state
            .lock()
            .map_err(|_| DASHBOARD_UNAVAILABLE.to_owned())?;
        if let Some(existing) = Self::native_board_in(&current)? {
            return Ok(existing); // stable identity/label; do not rewrite file or widgets
        }
        let name = name.trim();
        if name.is_empty() {
            return Err(DASHBOARD_UNAVAILABLE.into());
        }
        let row =
            dashboard_rules::dashboard_to_record(&empty_dashboard(DEFAULT_DASHBOARD_ID, name));
        let board = datazen_ui_api::NativeDashboardBoard {
            id: row.id.clone(),
            name: row.name.clone(),
        };
        let mut candidate = current.clone();
        candidate.dashboards.push(row);
        publish(self, &candidate).map_err(|_| DASHBOARD_UNAVAILABLE.to_owned())?;
        *current = candidate;
        Ok(board)
    }
}
