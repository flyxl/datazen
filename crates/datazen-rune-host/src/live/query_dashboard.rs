//! Bind one completed query from this host to the dashboard recipe use case.
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use datazen::execution::{application::ConnectionUseCases as _, ExecutionState};
use datazen::shared::id::ExecutionId;
use datazen_ui_api::{
    ChartConfig, NativeDashboardCaptureError, NativeDashboardQueryChart, NativeQueryArtifact,
    NativeWorkflowDashboardBindError, NativeWorkflowDashboardBinding,
    NativeWorkflowDashboardTarget,
};

use super::{live_query_export, LiveAdapter};

const MAX_QUERY_SOURCES: usize = 48;
const MAX_QUERY_TEXT_BYTES: usize = 128 * 1024;
const CHART_ROWS: usize = 1000;
const READ_INTERVAL: Duration = Duration::from_secs(5);

type ChartResult = Result<Arc<NativeDashboardQueryChart>, NativeDashboardCaptureError>;
struct CachedChart {
    updated: Instant,
    chart: ChartResult,
}

#[derive(Default)]
pub(super) struct QueryDashboard {
    sources: Mutex<VecDeque<(NativeQueryArtifact, Arc<str>)>>,
    charts: Mutex<HashMap<String, CachedChart>>,
}

impl QueryDashboard {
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
        if self.profiles.revision_of(connection) != provenance.config_revision.get()
            || self.plain_config(connection).is_err()
        {
            return Err(Error::CaptureUnavailable);
        }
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
            provenance.requested_target.namespace.database,
        )
    }

    pub(super) fn dashboard_query_chart(
        &self,
        board: &str,
        widget: &str,
        workflow: &str,
    ) -> ChartResult {
        let (source, config) = self.dashboard_store.query_chart(board, widget, workflow)?;
        let mut cache = self
            .query_dashboard
            .charts
            .lock()
            .map_err(|_| NativeDashboardCaptureError::Unavailable)?;
        if let Some(entry) = cache
            .get(widget)
            .filter(|entry| entry.updated.elapsed() < READ_INTERVAL)
        {
            return entry.chart.clone();
        }
        let chart = self
            .sync_runtime
            .block_on(live_query_export::retained_table(
                &self.runtime,
                &source,
                CHART_ROWS,
            ))
            .map(|table| Arc::new(NativeDashboardQueryChart { config, table }))
            .map_err(|_| NativeDashboardCaptureError::NoLongerRetained);
        if cache.len() >= MAX_QUERY_SOURCES && !cache.contains_key(widget) {
            cache.clear();
        }
        cache.insert(
            widget.to_owned(),
            CachedChart {
                updated: Instant::now(),
                chart: chart.clone(),
            },
        );
        chart
    }
}
