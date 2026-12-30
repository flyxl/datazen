//! Scheduled occurrences run on the existing worker Runtime. Only the
//! projected widget run is published to the UI, never a delegated artifact.
use super::*;
use crate::live::{HostAnswer, RuntimeConnectionUseCases};
use datazen::{
    dashboard::{
        application::alert::evaluate_run_alert,
        domain::types::{AlertChannel, WidgetRunStatus},
    },
    execution::{
        application::{
            requests::{CommandCall, ExecuteAtTargetRequest},
            ConnectionUseCases,
        },
        ExecutionErrorCode, ExecutionState, IdempotentOperation,
    },
    monitor::application::{
        notifications::{AlertChannelState, PendingNotification},
        occurrence, MonitorEngine, MonitorHost,
    },
    shared::id::Counter,
};
use datazen_ui_api::AdapterDelivery;
use std::{
    sync::{mpsc::Sender, Mutex},
    time::Duration,
};

pub(in crate::live) struct Host {
    authority: Arc<Authority>,
    runtime: Arc<RuntimeConnectionUseCases>,
    settings: Arc<Mutex<serde_json::Value>>,
    answers: Sender<HostAnswer>,
    alerts: Mutex<AlertChannelState>,
    http: Option<reqwest::Client>,
}

impl Host {
    pub(in crate::live) fn new(
        authority: Arc<Authority>,
        runtime: Arc<RuntimeConnectionUseCases>,
        settings: Arc<Mutex<serde_json::Value>>,
        answers: Sender<HostAnswer>,
    ) -> Arc<Self> {
        Arc::new(Self {
            authority,
            runtime,
            settings,
            answers,
            alerts: Mutex::default(),
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(10))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .ok(),
        })
    }

    pub(in crate::live) fn start(
        self: &Arc<Self>,
        runtime: &tokio::runtime::Runtime,
    ) -> Arc<MonitorEngine> {
        let engine = MonitorEngine::new(self.clone());
        let _entered = runtime.enter();
        engine.start();
        let authority = self.authority.clone();
        let worker = engine.clone();
        tokio::spawn(async move {
            loop {
                authority.reload.notified().await;
                if worker.is_stopped() {
                    break;
                }
                if worker.reload().await.is_err() {
                    tracing::warn!("Rune monitor schedule reload failed");
                }
            }
        });
        engine
    }

    fn preferences(&self) -> datazen::settings::domain::MonitorSettings {
        self.settings
            .lock()
            .ok()
            .and_then(|doc| serde_json::from_value(doc.get("monitor")?.clone()).ok())
            .unwrap_or_default()
    }

    async fn query(
        &self,
        approval: &Approval,
        recipe: Recipe,
        widget: &DashboardWidget,
        id: String,
    ) -> Result<WidgetRun, String> {
        let context = approval.grant.context();
        let token = self
            .runtime
            .issue_submission_token(&context, IdempotentOperation::ExecuteAtTarget, None)
            .await
            .map_err(|_| "monitor admission unavailable")?;
        let started_at = Utc::now().to_rfc3339();
        let deadline = tokio::time::Instant::now()
            + Duration::from_secs(
                datazen::dashboard::application::execute::DEFAULT_QUERY_TIMEOUT_SEC,
            );
        let receipt = tokio::time::timeout_at(
            deadline,
            self.runtime.execute_at_target(
                &context,
                ExecuteAtTargetRequest {
                    target: recipe.scope.target,
                    expected_config_revision: Counter::new(recipe.scope.config_revision),
                    call: CommandCall {
                        command: recipe.scope.command,
                        input: serde_json::json!({ "sql": recipe.sql }),
                    },
                    idempotency_key: token.idempotency_key,
                },
            ),
        )
        .await
        .map_err(|_| "monitor query admission timed out without a receipt")?
        .map_err(|_| "monitor query dispatch was not confirmed")?;
        let wait = || async {
            loop {
                let view = self
                    .runtime
                    .get_execution(&context, receipt.execution_id.clone())
                    .await
                    .map_err(|_| "monitor result is no longer authorized")?;
                if view.state.is_terminal() {
                    return Ok::<_, &'static str>(view);
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        };
        let (view, deadline_reached) = match tokio::time::timeout_at(deadline, wait()).await {
            Ok(result) => (result?, false),
            Err(_) => {
                // Ask Runtime to cancel the admitted occurrence. Only a
                // confirmed terminal result can become a run or notification.
                let grace = tokio::time::Instant::now() + Duration::from_secs(5);
                let _ = tokio::time::timeout_at(
                    grace,
                    self.runtime
                        .cancel_execution(&context, receipt.execution_id.clone()),
                )
                .await;
                (
                    tokio::time::timeout_at(grace, wait()).await.map_err(|_| {
                        "monitor query deadline elapsed without a terminal result"
                    })??,
                    true,
                )
            }
        };
        let mut run = WidgetRun {
            id,
            dashboard_id: approval.grant.dashboard_id.clone(),
            widget_id: widget.id.clone(),
            workflow_id: widget.workflow_id.clone(),
            started_at,
            finished_at: Utc::now().to_rfc3339(),
            status: WidgetRunStatus::Ok,
            error: None,
            row_count: 0,
            columns: vec![],
            rows: vec![],
            alert_fired: None,
            alert_value: None,
        };
        match (view.state, view.error_code) {
            (ExecutionState::Succeeded, None) => {
                let [artifact] = view.artifact_ids.as_slice() else {
                    return Err("monitor result unavailable".into());
                };
                let mut header = None;
                let mut width = None;
                for index in 0.. {
                    let chunk = self
                        .runtime
                        .read_artifact_chunk(&context, artifact.clone(), Counter::new(index))
                        .await
                        .map_err(|_| "monitor result unavailable")?;
                    if !chunk.complete
                        || chunk.source.execution_id != receipt.execution_id
                        || chunk.source.statement_index != 0
                        || chunk.published_byte_length.get() > 16 * 1024 * 1024
                        || chunk.published_chunk_count.get() > 4096
                    {
                        return Err("monitor result is incomplete or too large".into());
                    }
                    if let Some(output) = chunk.output {
                        if output["kind"] == "statementMetadata" {
                            let columns = output["columns"]
                                .as_array()
                                .ok_or("monitor columns unavailable")?;
                            let names: Vec<String> = columns
                                .iter()
                                .map(|column| {
                                    column["name"]
                                        .as_str()
                                        .map(str::to_owned)
                                        .ok_or("monitor column name unavailable")
                                })
                                .collect::<Result<_, _>>()?;
                            if header.as_ref().is_some_and(|prior| prior != &names) {
                                return Err("monitor result columns changed".into());
                            }
                            header = Some(names);
                        } else if let Ok(batch) = serde_json::from_value::<
                            datazen_driver_api::resource::ResultChunk,
                        >(output)
                        {
                            if batch.statement_index != 0 {
                                return Err("monitor statement identity changed".into());
                            }
                            for row in batch.rows {
                                if width.is_some_and(|prior| prior != row.len()) {
                                    return Err("monitor result row width changed".into());
                                }
                                width = Some(row.len());
                                run.row_count = run
                                    .row_count
                                    .checked_add(1)
                                    .ok_or("monitor row count overflow")?;
                                if run.rows.len()
                                    < datazen::dashboard::application::execute::MAX_RUN_ROWS
                                {
                                    run.rows.push(
                                        row.into_iter()
                                            .map(|cell| {
                                                serde_json::to_value(cell)
                                                    .map_err(|_| "monitor result is unavailable")
                                            })
                                            .collect::<Result<_, _>>()?,
                                    );
                                }
                            }
                        }
                    }
                    if index + 1 >= chunk.published_chunk_count.get() {
                        break;
                    }
                }
                run.columns = header.ok_or("monitor columns unavailable")?;
                if width.is_some_and(|value| value != run.columns.len()) {
                    return Err("monitor result has mismatched columns".into());
                }
                evaluate_run_alert(&mut run, widget);
            }
            (ExecutionState::Failed, Some(ExecutionErrorCode::SqlError)) => {
                run.status = WidgetRunStatus::Error;
                run.error = Some("The scheduled query failed.".into());
            }
            (ExecutionState::Cancelled, _) if deadline_reached => {
                run.status = WidgetRunStatus::Timeout;
                run.error = Some("The scheduled query timed out.".into());
            }
            (ExecutionState::Failed, Some(ExecutionErrorCode::Timeout)) => {
                run.status = WidgetRunStatus::Timeout;
                run.error = Some("The scheduled query timed out.".into());
            }
            _ => return Err("monitor SQL outcome could not be confirmed".into()),
        }
        Ok(run)
    }

    pub(in crate::live) async fn observe_interactive(
        &self,
        board: &str,
        widget: &str,
        workflow: &str,
        status: WidgetRunStatus,
        alert: Option<(bool, f64)>,
    ) {
        let Some((board, widget, _)) = self.authority.dashboards.monitored_widget(board, widget)
        else {
            return;
        };
        if widget.workflow_id != workflow {
            return;
        }
        let now = Utc::now().to_rfc3339();
        let run = WidgetRun {
            id: uuid::Uuid::new_v4().to_string(),
            dashboard_id: board.id.clone(),
            widget_id: widget.id.clone(),
            workflow_id: workflow.to_owned(),
            started_at: now.clone(),
            finished_at: now,
            status,
            error: None,
            row_count: 0,
            columns: vec![],
            rows: vec![],
            alert_fired: alert.map(|(fired, _)| fired),
            alert_value: alert.map(|(_, value)| value),
        };
        self.send_notifications(&board, &widget, &run).await;
    }

    async fn send_notifications(
        &self,
        board: &Dashboard,
        widget: &DashboardWidget,
        run: &WidgetRun,
    ) {
        let notices = self
            .alerts
            .lock()
            .map(|mut state| state.process_run_state(&board.id, &board.name, widget, run))
            .unwrap_or_default();
        let webhook = self.preferences().default_webhook_url;
        for notice in notices {
            match notice {
                PendingNotification::QueryFailureWarning { title, body } => {
                    self.notify_app(title, body)
                }
                PendingNotification::Alert {
                    title,
                    body,
                    channels,
                    payload,
                } => {
                    for channel in channels {
                        match channel {
                            AlertChannel::App => self.notify_app(title.clone(), body.clone()),
                            AlertChannel::Webhook => {
                                if let (Some(url), Some(http)) =
                                    (webhook.as_deref(), self.http.as_ref())
                                {
                                    if !http
                                        .post(url)
                                        .json(&payload)
                                        .send()
                                        .await
                                        .is_ok_and(|response| response.status().is_success())
                                    {
                                        tracing::warn!("Rune monitor webhook delivery failed");
                                    }
                                }
                            }
                            // React's desktop host also reserves email without a sender.
                            AlertChannel::Email => {}
                        }
                    }
                }
            }
        }
    }

    fn notify_app(&self, title: String, body: String) {
        #[cfg(target_os = "macos")]
        {
            // Fixed program. PostgreSQL/result text is passed only as arguments.
            let (os_title, os_body) = (title.clone(), body.clone());
            tokio::task::spawn_blocking(move || {
                let _ = std::process::Command::new("/usr/bin/osascript")
                    .args([
                        "-e",
                        "on run argv",
                        "-e",
                        "display notification (item 2 of argv) with title (item 1 of argv)",
                        "-e",
                        "end run",
                        "--",
                        &os_title,
                        &os_body,
                    ])
                    .output();
            });
        }
        let _ = self.answers.send(HostAnswer::Deliver(
            AdapterDelivery::NativeDashboardNotification { title, body },
        ));
    }
}

#[async_trait::async_trait]
impl MonitorHost for Host {
    async fn dashboards(&self) -> Result<Vec<Dashboard>, String> {
        let mut boards = repository::list_dashboards(
            &crate::dashboards::host_scope(),
            self.authority.dashboards.as_ref(),
        )
        .map_err(|_| "monitor dashboards unavailable")?;
        for board in &mut boards {
            board.widgets.retain(|widget| {
                self.authority
                    .store
                    .get(&board.id, &widget.id)
                    .ok()
                    .flatten()
                    .is_some_and(|approval| {
                        !approval.grant.revoked && approval.grant.expires_at > Utc::now()
                    })
            });
        }
        Ok(boards)
    }

    async fn max_concurrent_queries(&self) -> usize {
        self.preferences().max_concurrent_queries.clamp(1, 16) as usize
    }

    async fn execute_widget(&self, _: &str, _: &DashboardWidget) -> Result<WidgetRun, String> {
        Err("Interactive reports use the explicit refresh path.".into())
    }

    async fn scheduled_authorization(
        &self,
        board: &str,
        widget: &DashboardWidget,
    ) -> Result<MonitorGrant, String> {
        let approval = self
            .authority
            .store
            .get(board, &widget.id)?
            .ok_or("monitor authorization missing")?;
        self.authority
            .reviewed(&approval.grant.context())
            .await
            .map_err(|_| "monitor authorization changed")?;
        Ok(approval.grant)
    }

    async fn execute_scheduled_widget(
        &self,
        board: &str,
        widget: &DashboardWidget,
        grant: &MonitorGrant,
    ) -> Result<WidgetRun, String> {
        let (approval, recipe) = self
            .authority
            .reviewed(&grant.context())
            .await
            .map_err(|_| "monitor authorization changed")?;
        if &approval.grant != grant {
            return Err("monitor authorization changed".into());
        }
        let interval = u64::from(
            widget
                .refresh
                .interval_secs()
                .ok_or("monitor interval missing")?,
        );
        let revision = occurrence::definition_revision(grant, interval)?;
        let now = Utc::now().timestamp();
        let scheduled = now - now.rem_euclid(interval as i64);
        let key = occurrence::idempotency_key(
            &occurrence::schedule_id(board, &widget.id),
            &revision,
            scheduled,
        );
        if !self
            .authority
            .store
            .claim(key.as_str(), &approval, scheduled, now, interval as i64)?
        {
            return Err("monitor occurrence already accepted".into());
        }
        let run = self
            .query(&approval, recipe, widget, key.to_string())
            .await?;
        let (checked, _) = self
            .authority
            .reviewed(&grant.context())
            .await
            .map_err(|_| "monitor authorization changed after dispatch")?;
        let (_, current, _) = self
            .authority
            .enabled_widget(board, &widget.id)
            .map_err(|_| "monitor widget changed")?;
        if checked != approval || &current != widget {
            return Err("monitor widget changed".into());
        }
        let settings = self.preferences();
        if !self.authority.store.complete(
            &run,
            &approval,
            settings.run_retention_count,
            settings.run_retention_days,
        )? {
            return Err("monitor occurrence changed".into());
        }
        Ok(run)
    }

    async fn deliver_run(&self, board: &str, widget: &DashboardWidget, run: &WidgetRun) {
        let Some((current, _, _)) = self
            .authority
            .dashboards
            .monitored_widget(board, &widget.id)
        else {
            return;
        };
        let _ = self.answers.send(HostAnswer::Deliver(
            AdapterDelivery::NativeDashboardScheduleUpdated,
        ));
        self.send_notifications(&current, widget, run).await;
    }
}

pub(in crate::live) fn project(
    run: WidgetRun,
) -> Option<datazen_ui_api::native_dashboard_widget_edit::ScheduledRun> {
    use datazen_ui_api::{
        dashboard_types::{NativeWorkflowDashboardColumn, NativeWorkflowDashboardTable},
        native_dashboard_widget_edit::ScheduledRun,
        NativeDashboardQueryRunStatus as Status, NativeDashboardQueryRunSummary,
    };
    let observed_at_ms = chrono::DateTime::parse_from_rfc3339(&run.finished_at)
        .ok()?
        .timestamp_millis();
    let status = match run.status {
        WidgetRunStatus::Ok => Status::Succeeded,
        WidgetRunStatus::Error => Status::SqlError,
        WidgetRunStatus::Timeout => Status::Timeout,
    };
    let columns = run
        .columns
        .into_iter()
        .map(|name| NativeWorkflowDashboardColumn {
            name,
            data_type: String::new(),
            nullable: true,
        })
        .collect();
    Some(ScheduledRun {
        summary: NativeDashboardQueryRunSummary {
            run_id: run.id,
            observed_at_ms,
            status,
        },
        table: NativeWorkflowDashboardTable {
            columns,
            truncated: run.row_count as usize > run.rows.len(),
            rows: run.rows,
        },
        alert_fired: run.alert_fired == Some(true),
    })
}
