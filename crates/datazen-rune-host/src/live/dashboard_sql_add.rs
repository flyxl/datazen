//! Capture one live SQL session and visible board per opening. No SQL or
//! network call is dispatched by either step.
use super::*;
use datazen_ui_api::native_dashboard_sql_add::{Error, LeaseId, Prepared, Request};
pub(super) struct Draft {
    pub(super) id: LeaseId,
    board: crate::dashboards::stock_sql_add::BoardLease,
    owner: QueuedSqlOwner,
    database: String,
}

impl LiveAdapter {
    pub(super) fn prepare_stock_add(&mut self, board_id: &str) -> Result<Prepared,Error> {
        self.dashboard_sql_add_draft = None;
        let session = self.session.lock().map_err(|_| Error::Unavailable)?;
        let owner = QueuedSqlAdmission::snapshot(&session)
            .filter(|o| !o.connection.trim().is_empty()).ok_or(Error::Unavailable)?;
        let database = session.database.as_ref()
            .filter(|d| session.dashboard_save_database_verified && !d.trim().is_empty()).cloned().ok_or(Error::Unavailable)?;
        let board = self.dashboard_store.stock_add_lease(board_id).map_err(|_| Error::Unavailable)?;
        let id = LeaseId::from_host_id(uuid::Uuid::new_v4().to_string());
        let prepared = Prepared { lease: id.clone(), board_id: board_id.to_owned(), connection_id: owner.connection.clone() };
        self.dashboard_sql_add_draft = Some(Draft { id, board, owner, database });
        Ok(prepared)
    }

    pub(super) fn save_stock_add(&mut self, request: Request) -> Result<String,Error> {
        if !self.dashboard_sql_add_draft.as_ref().is_some_and(|d| d.id == request.lease) { return Err(Error::Stale); }
        let draft = self.dashboard_sql_add_draft.take().ok_or(Error::Stale)?;
        let session = self.session.lock().map_err(|_| Error::Unavailable)?;
        if request.board_id != crate::dashboards::DEFAULT_DASHBOARD_ID || request.connection_id != draft.owner.connection
            || QueuedSqlAdmission::snapshot(&session).as_ref() != Some(&draft.owner)
            || !session.dashboard_save_database_verified || session.database.as_deref() != Some(draft.database.as_str()) { return Err(Error::Stale); }
        if request.sql.len() > 1024 * 1024 || request.sql.trim().is_empty() || request.sql.contains('\0')
            || request.title.as_deref().is_some_and(|t| datazen_ui_api::native_dashboard_widget_edit::validate_title(t).is_err()) { return Err(Error::InvalidInput); }
        let chart = request.chart_config.map(|c| {
            if c.time_domain.is_some() || c.time_ticks.is_some() || c.y_axes.len() > 256
                || c.y_axes.iter().chain(c.x_axis.iter()).chain(c.group_by.iter()).chain(std::iter::once(&c.color_scheme))
                    .any(|s| s.len() > 1024 || s.chars().any(char::is_control)) { return Err(Error::InvalidInput); }
            let raw = serde_json::to_value(c).map_err(|_| Error::InvalidInput)?;
            serde_json::from_value::<datazen::dashboard::domain::types::ChartConfig>(raw).map_err(|_| Error::InvalidInput)
        }).transpose()?;
        let host = crate::dashboards::HostWidgets::new(Arc::clone(&self.workflows), Arc::clone(&self.dashboard_store))
            .with_report_database(Some(draft.database)).with_stock_add(draft.board);
        let view = match request.view_mode {
            datazen_ui_api::dashboard_types::ViewMode::Chart => ViewMode::Chart,
            datazen_ui_api::dashboard_types::ViewMode::Table => ViewMode::Table,
        };
        let result = futures_executor::block_on(create_widget_from_sql(&crate::dashboards::host_scope(), &host,
            &request.board_id, &request.connection_id, &request.sql, request.title.map(|t| t.trim().to_owned()), view, chart))
            .map_err(|_| Error::PersistFailed)?;
        // Keep the same owner locked through the commit; no reconnect/retry.
        drop(session);
        Ok(result.widget.id)
    }
}
