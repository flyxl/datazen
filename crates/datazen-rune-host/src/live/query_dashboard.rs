//! Bind one completed query from this host to the dashboard recipe use case.
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use datazen::connection::{application::ConnectionService, domain::NamespaceTarget};
use datazen::execution::application::requests::{CommandCall, ExecuteAtTargetRequest};
use datazen::execution::{ExecutionTarget, IdempotentOperation};
use datazen::shared::id::{ConnectionId, Counter};
use datazen::workflow::{WorkflowStep, WorkflowVisibility};
use sha2::{Digest, Sha256};

use datazen::execution::{application::ConnectionUseCases as _, ExecutionState};
use datazen::shared::id::ExecutionId;
use datazen_ui_api::{
    ChartConfig, NativeDashboardCaptureError, NativeDashboardQueryChart,
    NativeDashboardQueryChartConfigRevision, NativeDashboardQueryRefresh, NativeQueryArtifact,
    NativeWorkflowDashboardBindError, NativeWorkflowDashboardBinding,
    NativeWorkflowDashboardTarget,
};

use super::{
    live_query_command, live_query_export,
    live_sqlite_script::{ResultPages, ScriptDialect},
    LiveAdapter, RuntimeConnectionUseCases, WorkflowRegistry,
};

const MAX_QUERY_SOURCES: usize = 48;
const MAX_QUERY_TEXT_BYTES: usize = 128 * 1024;
const CHART_ROWS: usize = 1000;
const READ_INTERVAL: Duration = Duration::from_secs(5);

type ChartResult = Result<Arc<NativeDashboardQueryChart>, NativeDashboardCaptureError>;
struct CachedChart {
    source: NativeQueryArtifact,
    config_revision: Option<NativeDashboardQueryChartConfigRevision>,
    updated: Instant,
    chart: ChartResult,
}

#[derive(Default)]
pub(super) struct QueryDashboard {
    sources: Mutex<VecDeque<(NativeQueryArtifact, Arc<str>)>>,
    charts: Mutex<HashMap<String, CachedChart>>,
    bar_alerts: Mutex<HashMap<u64, (u32, bool, i64)>>,
}

impl QueryDashboard {
    pub(super) fn bar_alert(&self, id: u64, generation: u32) -> bool {
        self.bar_alerts.lock().is_ok_and(|alerts| {
            alerts
                .get(&id)
                .is_some_and(|(current, fired, _)| *current == generation && *fired)
        })
    }

    pub(super) fn accept_bar_alert(&self, id: u64, generation: u32, fired: bool) {
        if let Ok(mut alerts) = self.bar_alerts.lock() {
            alerts.insert(
                id,
                (generation, fired, chrono::Utc::now().timestamp_millis()),
            );
        }
    }

    pub(super) fn bar_observed_at(&self, id: u64) -> Option<i64> {
        self.bar_alerts
            .lock()
            .ok()?
            .get(&id)
            .map(|(_, _, observed)| *observed)
    }

    pub(super) fn remember(&self, source: &NativeQueryArtifact, sql: &str) {
        if sql.len() > MAX_QUERY_TEXT_BYTES {
            return;
        }
        if let Ok(mut sources) = self.sources.lock() {
            if sources.len() == MAX_QUERY_SOURCES {
                sources.pop_front();
            }
            sources.push_back((source.clone(), Arc::from(sql)));
        }
    }

    pub(super) fn forget_chart(&self, widget: &str) {
        if let Ok(mut cache) = self.charts.lock() {
            cache.remove(widget);
        }
    }

    pub(super) fn sql(&self, source: &NativeQueryArtifact) -> Option<Arc<str>> {
        self.sources
            .lock()
            .ok()?
            .iter()
            .rev()
            .find(|(candidate, _)| candidate == source)
            .map(|(_, sql)| Arc::clone(sql))
    }
}

impl LiveAdapter {
    pub(super) fn attach_query_dashboard(
        &self,
        target: NativeWorkflowDashboardTarget,
        source: &NativeQueryArtifact,
        title: &str,
        config: ChartConfig,
    ) -> Result<NativeWorkflowDashboardBinding, NativeWorkflowDashboardBindError> {
        use NativeWorkflowDashboardBindError as Error;
        let sql = self
            .query_dashboard
            .sql(source)
            .ok_or(Error::CaptureUnavailable)?;
        let config = serde_json::to_value(config)
            .ok()
            .and_then(|value| serde_json::from_value(value).ok())
            .ok_or(Error::CaptureUnavailable)?;
        let context = crate::host_request_context();
        let execution = self
            .sync_runtime
            .block_on(
                self.runtime
                    .get_execution(context, ExecutionId::new(&source.execution_id)),
            )
            .map_err(|_| Error::CaptureUnavailable)?;
        if execution.state != ExecutionState::Succeeded
            || execution.artifact_ids.len() != 1
            || execution.artifact_ids[0].as_str() != source.artifact_id
        {
            return Err(Error::CaptureUnavailable);
        }
        let provenance = execution.provenance.ok_or(Error::CaptureUnavailable)?;
        let connection = provenance.connection_id.as_str();
        let profile = self
            .plain_config(connection)
            .map_err(|_| Error::CaptureUnavailable)?;
        if self.profiles.revision_of(connection) != provenance.config_revision.get() {
            return Err(Error::CaptureUnavailable);
        }
        let database = provenance.requested_target.namespace.database;
        let binding = refresh_binding(&profile, database.as_deref(), &sql);
        self.sync_runtime
            .block_on(live_query_export::retained_table(
                &self.runtime,
                source,
                CHART_ROWS,
            ))
            .map_err(|_| Error::CaptureUnavailable)?;
        self.dashboard_store.bind_query_chart(
            &self.workflows,
            target,
            source.clone(),
            connection,
            &sql,
            title,
            config,
            database,
            binding,
        )
    }

    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    pub(super) fn captured_report_authority(
        &self,
        anchor: &crate::startup_diagnostics_consent::ProfileAnchor,
        owner: &super::QueuedSqlOwner,
        source: &crate::dashboards::CapturedAddSource,
    ) -> Option<[u8; 32]> {
        let (recipe, revision) = self.workflow_edit_store.verified_captured_query_recipe(
            anchor,
            &self.data_dir,
            &source.workflow,
        )?;
        if recipe.connection.as_deref() != Some(owner.connection.as_str())
            || recipe.database.as_deref() != Some("main")
            || !recipe.blocks.is_empty()
            || !recipe.variables.is_empty()
            || recipe.schedule.is_some()
        {
            return None;
        }
        let [WorkflowStep::Query {
            sql,
            connection: None,
            database: None,
            ..
        }] = recipe.steps.as_slice()
        else {
            return None;
        };
        let profile = self.plain_config(&owner.connection).ok()?;
        if !ScriptDialect::linked_driver(&profile.database_type)
            .is_some_and(|d| d.is_single_read_select(sql))
            || refresh_binding(&profile, recipe.database.as_deref(), sql) != source.refresh_binding
        {
            return None;
        }
        let table = self
            .sync_runtime
            .block_on(live_query_export::retained_table(
                &self.runtime,
                &source.artifact,
                CHART_ROWS,
            ))
            .ok()?;
        if table.rows.is_empty()
            || table.truncated
            || table.columns.iter().map(|c| c.name.as_str()).ne(source
                .artifact
                .columns
                .iter()
                .map(String::as_str))
        {
            return None;
        }
        Some(revision)
    }

    pub(super) fn verify_retained_dashboard_view_artifact(
        &self,
        source: &NativeQueryArtifact,
    ) -> Option<()> {
        let table = self
            .sync_runtime
            .block_on(live_query_export::retained_table(
                &self.runtime,
                source,
                CHART_ROWS,
            ))
            .ok()?;
        // The existing chart route may display bounded or empty artifacts;
        // confirm exact column lineage without widening either behavior.
        table
            .columns
            .iter()
            .map(|c| c.name.as_str())
            .eq(source.columns.iter().map(String::as_str))
            .then_some(())
    }

    pub(super) fn dashboard_query_chart(
        &self,
        board: &str,
        widget: &str,
        workflow: &str,
    ) -> ChartResult {
        let (source, config, config_revision, preferred_display) =
            self.dashboard_store.query_chart(board, widget, workflow)?;
        let mut cache = self
            .query_dashboard
            .charts
            .lock()
            .map_err(|_| NativeDashboardCaptureError::Unavailable)?;
        if let Some(entry) = cache.get(widget).filter(|entry| {
            entry.source == source
                && entry.config_revision == config_revision
                && entry.updated.elapsed() < READ_INTERVAL
        }) {
            return entry.chart.clone();
        }
        let chart = self
            .sync_runtime
            .block_on(live_query_export::retained_table(
                &self.runtime,
                &source,
                CHART_ROWS,
            ))
            .map(|table| {
                Arc::new(NativeDashboardQueryChart {
                    config,
                    table,
                    config_revision: config_revision.clone(),
                    preferred_display,
                })
            })
            .map_err(capture_error);
        if cache.len() >= MAX_QUERY_SOURCES && !cache.contains_key(widget) {
            cache.clear();
        }
        cache.insert(
            widget.to_owned(),
            CachedChart {
                source,
                config_revision,
                updated: Instant::now(),
                chart: chart.clone(),
            },
        );
        chart
    }
}

pub(super) fn capture_error(
    error: live_query_export::RetainedTableError,
) -> NativeDashboardCaptureError {
    use live_query_export::RetainedTableError;
    match error {
        RetainedTableError::Missing => NativeDashboardCaptureError::NoLongerRetained,
        RetainedTableError::Denied => NativeDashboardCaptureError::PermissionDenied,
        RetainedTableError::Invalid | RetainedTableError::TooLarge => {
            NativeDashboardCaptureError::Unavailable
        }
    }
}

// Fingerprint the exact read recipe and profile endpoint. Credentials,
// cosmetic preferences and transient revision counters never enter this seal.
pub(super) fn refresh_binding(
    profile: &datazen_driver_api::ConnectionConfig,
    database: Option<&str>,
    sql: &str,
) -> String {
    let identity = serde_json::json!([
        profile.id,
        profile.database_type,
        profile.host,
        profile.port,
        profile.database,
        profile.schema,
        profile.username,
        profile.ssl_mode,
        database,
        sql,
    ]);
    format!("{:x}", Sha256::digest(identity.to_string().as_bytes()))
}

async fn refresh_profile(
    service: &ConnectionService,
    connection: &str,
) -> Result<datazen_driver_api::ConnectionConfig, NativeDashboardCaptureError> {
    use NativeDashboardCaptureError as Error;
    let profile = service
        .get(&crate::host_connection_scope(), connection)
        .await
        .map_err(|_| Error::Unavailable)?
        .ok_or(Error::PermissionDenied)?;
    crate::live_tunnels::require_direct_native_connection(&profile)
        .map_err(|_| Error::PermissionDenied)?;
    Ok(profile)
}

pub(super) async fn refresh(
    runtime: &Arc<RuntimeConnectionUseCases>,
    profiles: &crate::backend::HostProfiles,
    service: &ConnectionService,
    workflows: &WorkflowRegistry,
    dashboards: &crate::dashboards::FileDashboardStore,
    request: &NativeDashboardQueryRefresh,
) -> Result<(), NativeDashboardCaptureError> {
    use NativeDashboardCaptureError as Error;
    let record = dashboards.query_refresh_record(request)?;
    let scope = crate::dashboards::host_scope();
    let recipe = workflows
        .get(&scope, &request.workflow_id)
        .await
        .ok_or(Error::IdentityMismatch)?;
    if recipe.visibility != WorkflowVisibility::DashboardHidden || !recipe.blocks.is_empty() {
        return Err(Error::PermissionDenied);
    }
    let [WorkflowStep::Query {
        sql,
        connection: None,
        database: None,
        ..
    }] = recipe.steps.as_slice()
    else {
        return Err(Error::PermissionDenied);
    };
    let connection = recipe
        .connection
        .as_deref()
        .ok_or(Error::PermissionDenied)?;
    let revision = Counter::new(profiles.revision_of(connection));
    let profile = refresh_profile(service, connection).await?;
    let binding = refresh_binding(&profile, recipe.database.as_deref(), sql);
    if record
        .binding
        .as_ref()
        .is_some_and(|expected| expected != &binding)
        || !ScriptDialect::linked_driver(&profile.database_type)
            .is_some_and(|dialect| dialect.is_single_read_select(sql))
    {
        return Err(Error::PermissionDenied);
    }
    let context = crate::host_request_context();
    let token = runtime
        .issue_submission_token(context, IdempotentOperation::ExecuteAtTarget, None)
        .await
        .map_err(query_error)?;
    let target = ExecutionTarget::new(
        ConnectionId::new(connection),
        NamespaceTarget::new(recipe.database.clone(), None, None, Vec::new()),
    );
    let receipt = runtime
        .execute_at_target(
            context,
            ExecuteAtTargetRequest {
                target,
                expected_config_revision: revision,
                call: CommandCall {
                    command: "query".into(),
                    input: serde_json::json!({"sql": sql}),
                },
                idempotency_key: token.idempotency_key,
            },
        )
        .await
        .map_err(query_error)?;
    let stop = std::sync::atomic::AtomicBool::new(false);
    let mut pages = ResultPages::new(1, false, None, false);
    let captured = live_query_command::capture(
        runtime,
        &receipt.execution_id,
        &stop,
        |_| {},
        |output| pages.push(output),
    )
    .await;
    // A capture/IO/retention failure is not itself an execution outcome.
    // Query only the exact issued receipt, and accept two terminal codes.
    let view = runtime
        .get_execution(context, receipt.execution_id.clone())
        .await
        .map_err(query_error)?;
    if view.execution_id != receipt.execution_id {
        return Err(Error::IdentityMismatch);
    }
    let failure = terminal_refresh_outcome(view.state, view.error_code)?;
    let profile = refresh_profile(service, connection).await?;
    if profiles.revision_of(connection) != revision.get()
        || refresh_binding(&profile, recipe.database.as_deref(), sql) != binding
        || !workflows
            .get(&scope, &request.workflow_id)
            .await
            .is_some_and(|current| {
                current.visibility == recipe.visibility
                    && current.blocks.is_empty()
                    && current.connection == recipe.connection
                    && current.database == recipe.database
                    && current.steps == recipe.steps
            })
    {
        return Err(Error::PermissionDenied);
    }
    if let Some(timeout) = failure {
        dashboards.commit_query_failure(
            request,
            &record,
            receipt.execution_id.as_str().to_owned(),
            timeout,
            binding,
        )?;
        return Err(Error::Unavailable);
    }
    let artifact = captured
        .map_err(|_| Error::Unavailable)?
        .ok_or(Error::Unavailable)?;
    if artifact.execution_id != receipt.execution_id.as_str()
        || view.artifact_ids.len() != 1
        || view.artifact_ids[0].as_str() != artifact.artifact_id
    {
        return Err(Error::IdentityMismatch);
    }
    let page = pages
        .finish()
        .map_err(|_| Error::Unavailable)?
        .into_iter()
        .next()
        .ok_or(Error::Unavailable)?
        .page
        .page;
    let source = NativeQueryArtifact {
        execution_id: artifact.execution_id,
        artifact_id: artifact.artifact_id,
        statement_index: 0,
        columns: page.columns,
        row_count: page.total_rows,
        writable_keys: Vec::new(),
    };
    let table = live_query_export::retained_table(runtime, &source, CHART_ROWS)
        .await
        .map_err(capture_error)?;
    let alert = record.alert.as_ref().and_then(|rule| {
        evaluate_alert(
            rule,
            &table
                .columns
                .iter()
                .map(|column| column.name.clone())
                .collect::<Vec<_>>(),
            &table.rows,
        )
    });
    let profile = refresh_profile(service, connection).await?;
    if profiles.revision_of(connection) != revision.get()
        || refresh_binding(&profile, recipe.database.as_deref(), sql) != binding
        || !workflows
            .get(&scope, &request.workflow_id)
            .await
            .is_some_and(|current| {
                current.visibility == recipe.visibility
                    && current.blocks.is_empty()
                    && current.connection == recipe.connection
                    && current.database == recipe.database
                    && current.steps == recipe.steps
            })
    {
        return Err(Error::PermissionDenied);
    }
    dashboards.update_query_refresh_with_alert(request, &record, source, binding, alert)
}

// None means a genuine success: the caller must still obtain and verify the
// exact retained artifact before committing it. Some(true) is timeout.
fn terminal_refresh_outcome(
    state: ExecutionState,
    code: Option<datazen::execution::ExecutionErrorCode>,
) -> Result<Option<bool>, NativeDashboardCaptureError> {
    use datazen::execution::ExecutionErrorCode as Code;
    match (state, code) {
        (ExecutionState::Failed, Some(Code::Timeout)) => Ok(Some(true)),
        (ExecutionState::Failed, Some(Code::SqlError)) => Ok(Some(false)),
        (ExecutionState::Succeeded, None) => Ok(None),
        _ => Err(NativeDashboardCaptureError::Unavailable),
    }
}
#[cfg(test)]
mod receipt_tests {
    use super::*;
    use datazen::execution::ExecutionErrorCode as Code;
    #[test]
    fn only_exact_accepted_terminal_classifications_are_indexable() {
        use ExecutionState::*;
        assert_eq!(
            terminal_refresh_outcome(Failed, Some(Code::Timeout)),
            Ok(Some(true))
        );
        assert_eq!(
            terminal_refresh_outcome(Failed, Some(Code::SqlError)),
            Ok(Some(false))
        );
        assert_eq!(terminal_refresh_outcome(Succeeded, None), Ok(None));
        for state in [Queued, Running, CancelRequested, Cancelled] {
            for code in [None, Some(Code::Timeout), Some(Code::SqlError)] {
                assert!(terminal_refresh_outcome(state, code).is_err());
            }
        }
        for code in [
            None,
            Some(Code::ProtocolError),
            Some(Code::ResourceLost),
            Some(Code::HostRejected),
            Some(Code::Cancelled),
            Some(Code::PipelineAborted),
        ] {
            assert!(terminal_refresh_outcome(Failed, code).is_err());
        }
    }
}

fn query_error(error: datazen::shared::error::ApiError) -> NativeDashboardCaptureError {
    use datazen::shared::error::ApiErrorCode;
    match error.code {
        ApiErrorCode::PermissionDenied
        | ApiErrorCode::NotFound
        | ApiErrorCode::ConfigRevisionMismatch => NativeDashboardCaptureError::PermissionDenied,
        _ => NativeDashboardCaptureError::Unavailable,
    }
}

/// The report editor refreshes the persisted source even when the navigator
/// still has a different connection open.
pub(super) async fn refresh_saved_sql(
    runtime: &Arc<RuntimeConnectionUseCases>,
    profiles: &crate::backend::HostProfiles,
    service: &ConnectionService,
    workflows: &WorkflowRegistry,
    dashboards: &crate::dashboards::FileDashboardStore,
    id: u64,
) -> Result<SavedSqlResult, String> {
    let scope = crate::dashboards::host_scope();
    let board_id = dashboards.legacy_chart_board(id)?;
    let unavailable = || "The saved SQL report is unavailable.".to_owned();
    let board = super::dashboard_rules::get_dashboard(&scope, dashboards, &board_id)
        .map_err(|_| unavailable())?;
    let mut matches = board
        .widgets
        .iter()
        .filter(|widget| crate::dashboards::widget_ui_id(&widget.id) == id);
    let widget = matches
        .next()
        .filter(|widget| board.enabled && widget.enabled)
        .ok_or_else(unavailable)?;
    if matches.next().is_some() {
        return Err(unavailable());
    }
    let recipe = workflows
        .get(&scope, &widget.workflow_id)
        .await
        .filter(crate::dashboards::stock_sql_add::is_generated_sql_definition)
        .ok_or_else(unavailable)?;
    let source = crate::dashboards::report_edit::source(&recipe).ok_or_else(unavailable)?;
    let revision = Counter::new(profiles.revision_of(&source.connection_id));
    let profile = refresh_profile(service, &source.connection_id)
        .await
        .map_err(|_| unavailable())?;
    if !ScriptDialect::linked_driver(&profile.database_type)
        .is_some_and(|dialect| dialect.is_single_read_select(&source.sql))
    {
        return Err("The saved dashboard refresh requires a single read-only SELECT.".into());
    }
    let context = crate::host_request_context();
    let token = runtime
        .issue_submission_token(context, IdempotentOperation::ExecuteAtTarget, None)
        .await
        .map_err(|_| unavailable())?;
    let receipt = runtime
        .execute_at_target(
            context,
            ExecuteAtTargetRequest {
                target: ExecutionTarget::new(
                    ConnectionId::new(&source.connection_id),
                    NamespaceTarget::new(source.database, None, None, Vec::new()),
                ),
                expected_config_revision: revision,
                call: CommandCall {
                    command: "query".into(),
                    input: serde_json::json!({"sql": source.sql}),
                },
                idempotency_key: token.idempotency_key,
            },
        )
        .await
        .map_err(|_| unavailable())?;
    let mut pages = ResultPages::new(1, false, None, false);
    let stop = std::sync::atomic::AtomicBool::new(false);
    live_query_command::capture(
        runtime,
        &receipt.execution_id,
        &stop,
        |_| {},
        |output| pages.push(output),
    )
    .await
    .map_err(|_| "The saved report query failed.".to_owned())?;
    let page = pages
        .finish()
        .map_err(|_| unavailable())?
        .into_iter()
        .next()
        .ok_or_else(unavailable)?
        .page
        .page;
    if page.columns.len() < 2 {
        return Err("The saved report query needs a label and a value column.".into());
    }
    let alert = widget.alert.as_ref().and_then(|rule| {
        evaluate_alert(
            rule,
            &page.columns,
            &page
                .rows
                .iter()
                .map(|row| row.iter().cloned().map(serde_json::Value::String).collect())
                .collect::<Vec<_>>(),
        )
    });
    let bars = page
        .rows
        .into_iter()
        .filter_map(|row| {
            let mut cells = row.into_iter();
            Some((cells.next()?, cells.next()?.trim().parse().unwrap_or(0)))
        })
        .collect();
    Ok(SavedSqlResult {
        bars,
        alert,
        board_id,
        widget_id: widget.id.clone(),
        workflow_id: widget.workflow_id.clone(),
    })
}

pub(super) struct SavedSqlResult {
    pub(super) bars: Vec<(String, u32)>,
    pub(super) alert: Option<(bool, f64)>,
    pub(super) board_id: String,
    pub(super) widget_id: String,
    pub(super) workflow_id: String,
}

fn evaluate_alert(
    rule: &datazen::dashboard::domain::types::AlertRule,
    columns: &[String],
    rows: &[Vec<serde_json::Value>],
) -> Option<(bool, f64)> {
    use datazen::dashboard::application::alert::{alert_op_str, eval_threshold, extract_metric};
    let value = extract_metric(columns, rows, rule)?;
    if !value.is_finite() {
        return None;
    }
    Some((
        eval_threshold(value, alert_op_str(rule.op), rule.threshold),
        value,
    ))
}
