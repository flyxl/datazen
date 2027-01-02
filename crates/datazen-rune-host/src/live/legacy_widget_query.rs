//! Legacy widget SQL source proof and chart data read.
use super::*;

/// One widget's chart bars (E2): the widget's hidden workflow carries its
/// query; the query runs through the execution use case over the live
/// session — the same path the editor's statements take — on the worker's
/// runtime, and the first two columns are the chart's label and value.
/// N13's synchronous form ran the same two reads on the adapter's runtime;
/// a remote driver made them unbounded, so they moved onto the job
/// channel whole.
/// Only the old Dashboard path uses this constraint. It preserves the
/// ordinary query executor on a matching source; it never binds an old
/// report to whatever connection happens to be active.
pub(super) struct LegacyWidgetSource<'a> {
    pub(super) queued: &'a QueuedSqlAdmission,
    pub(super) connection: Option<&'a str>,
    pub(super) database: Option<&'a str>,
    pub(super) query_connection: Option<&'a str>,
    pub(super) query_database: Option<&'a str>,
}

impl LegacyWidgetSource<'_> {
    pub(super) fn target_database(&self, live: &LiveSession) -> Result<Option<String>, String> {
        let QueuedSqlAdmission::ExactSql(Some(queued)) = self.queued else {
            return Err("Open the report's saved SQL connection before running it.".into());
        };
        if QueuedSqlAdmission::snapshot(live).as_ref() != Some(queued) {
            return Err("The SQL connection changed before the widget could run.".into());
        }
        let Some(saved) = self.connection.filter(|id| !id.trim().is_empty()) else {
            return Err("This report has no saved SQL connection. Choose a connection and save the report again.".into());
        };
        if saved != queued.connection || self.query_connection.is_some_and(|id| id != saved) {
            return Err("Open the report's saved SQL connection before running it.".into());
        }
        let available = |name: &str| {
            !name.trim().is_empty()
                && (live.database.as_deref() == Some(name)
                    || live
                        .catalog_databases
                        .iter()
                        .any(|database| database == name))
        };
        if self
            .database
            .zip(self.query_database)
            .is_some_and(|(workflow, step)| workflow != step)
            || [self.database, self.query_database]
                .into_iter()
                .flatten()
                .any(|name| !available(name))
        {
            return Err("Select the report's saved SQL database before running it.".into());
        }
        // Older reports without a database keep the current namespace of
        // their confirmed profile. Explicitly saved reports keep their own.
        Ok(self
            .query_database
            .or(self.database)
            .map(str::to_owned)
            .or_else(|| live.database.clone()))
    }
}

pub(super) async fn widget_bars(
    runtime: &Arc<RuntimeConnectionUseCases>,
    backend: &crate::backend::HostSessionBackend,
    profiles: &Arc<crate::backend::HostProfiles>,
    session: &Arc<Mutex<LiveSession>>,
    workflows: &Arc<WorkflowRegistry>,
    dashboard_store: &Arc<crate::dashboards::FileDashboardStore>,
    queued: &QueuedSqlAdmission,
    id: u64,
) -> Result<Vec<(String, u32)>, String> {
    let scope = crate::dashboards::host_scope();
    let board_id = dashboard_store.legacy_chart_board(id)?;
    let dashboard = dashboard_rules::get_dashboard(&scope, dashboard_store.as_ref(), &board_id)
        .map_err(|error| error.to_string())?;
    let mut widgets = dashboard
        .widgets
        .iter()
        .filter(|widget| crate::dashboards::widget_ui_id(&widget.id) == id);
    let widget = widgets.next().ok_or_else(|| format!("no widget {id}"))?;
    if widgets.next().is_some() {
        return Err("The dashboard report identity is ambiguous.".into());
    }
    // The Basic legacy entry path can queue every report, including
    // disabled cards. Only the trusted native catalog authorizes execution.
    if !widget.enabled {
        return Err("This dashboard report is disabled.".into());
    }
    let definition = workflows
        .get(&scope, &widget.workflow_id)
        .await
        .ok_or("the widget's workflow is missing")?;
    if board_id != crate::dashboards::DEFAULT_DASHBOARD_ID
        && !crate::dashboards::stock_sql_add::is_generated_sql_definition(&definition)
    {
        return Err("This dashboard report has no runnable SQL recipe.".into());
    }
    let (sql, query_connection, query_database) = definition
        .steps
        .iter()
        .find_map(|step| match step {
            WorkflowStep::Query {
                sql,
                connection,
                database,
                ..
            } => Some((sql, connection.as_deref(), database.as_deref())),
            _ => None,
        })
        .ok_or("the widget's workflow has no query step")?;
    let source = LegacyWidgetSource {
        queued,
        connection: definition.connection.as_deref(),
        database: definition.database.as_deref(),
        query_connection,
        query_database,
    };
    let page = run_query(runtime, backend, profiles, session, sql, Some(&source)).await?;
    if page.columns.len() < 2 {
        return Err("the widget's query needs two columns: label and value".into());
    }
    Ok(page
        .rows
        .iter()
        .filter_map(|row| {
            let label = row.first()?.clone();
            let value = row
                .get(1)
                .and_then(|text| text.trim().parse().ok())
                .unwrap_or(0);
            Some((label, value))
        })
        .collect())
}
