//! Revalidate an exact refresh and publish its bounded terminal history.

use super::*;

impl FileDashboardStore {
    pub(crate) fn query_refresh_record(
        &self,
        request: &NativeDashboardQueryRefresh,
    ) -> Result<QueryRefreshRecord, NativeDashboardCaptureError> {
        use NativeDashboardCaptureError as Error;
        let current = self.state.lock().map_err(|_| Error::Unavailable)?;
        if !self.known_board_shape || !Self::catalog_is_valid(&current) {
            return Err(Error::Unavailable);
        }
        let (_, raw, _) = self.rename_disk_snapshot(false).map_err(disk_error)?;
        super::super::native_chart_config::verified_document(&raw, &current).map_err(projection_error)?;
        let capture = current
            .query_captures
            .iter()
            .find(|capture| capture.matches(request))
            .ok_or(Error::IdentityMismatch)?;
        let widget = current
            .widgets
            .iter()
            .find(|widget| widget.id == request.widget_id && widget.enabled)
            .ok_or(Error::PermissionDenied)?;
        if !current
            .dashboards
            .iter()
            .any(|board| board.id == request.board_id && board.enabled)
        {
            return Err(Error::PermissionDenied);
        }
        Ok(QueryRefreshRecord {
            attachment: capture.source.clone(),
            displayed_source: capture.displayed_source().clone(),
            binding: capture.refresh_binding.clone(),
            last_run: capture.runs.last().map(|run| run.execution.clone()),
            alert: widget
                .alert_json
                .as_ref()
                .and_then(|json| serde_json::from_str(json).ok()),
            lifetime: capture.scope(&current).ok_or(Error::IdentityMismatch)?,
        })
    }

    #[cfg(test)]
    pub(crate) fn update_query_refresh(
        &self,
        request: &NativeDashboardQueryRefresh,
        previous: &QueryRefreshRecord,
        source: NativeQueryArtifact,
        binding: String,
    ) -> Result<(), NativeDashboardCaptureError> {
        self.update_query_refresh_with_alert(request, previous, source, binding, None)
    }

    pub(crate) fn update_query_refresh_with_alert(
        &self,
        request: &NativeDashboardQueryRefresh,
        previous: &QueryRefreshRecord,
        source: NativeQueryArtifact,
        binding: String,
        alert: Option<(bool, f64)>,
    ) -> Result<(), NativeDashboardCaptureError> {
        let execution = source.execution_id.clone();
        self.commit_query_run(
            request,
            previous,
            execution,
            RunResult::Succeeded(source),
            binding,
            alert,
        )
    }

    pub(crate) fn commit_query_failure(
        &self,
        request: &NativeDashboardQueryRefresh,
        previous: &QueryRefreshRecord,
        execution: String,
        timeout: bool,
        binding: String,
    ) -> Result<(), NativeDashboardCaptureError> {
        self.commit_query_run(
            request,
            previous,
            execution,
            if timeout {
                RunResult::Timeout
            } else {
                RunResult::SqlError
            },
            binding,
            None,
        )
    }

    fn commit_query_run(
        &self,
        request: &NativeDashboardQueryRefresh,
        previous: &QueryRefreshRecord,
        execution: String,
        result: RunResult,
        binding: String,
        alert: Option<(bool, f64)>,
    ) -> Result<(), NativeDashboardCaptureError> {
        use serde_json::value::{to_raw_value, RawValue};
        use NativeDashboardCaptureError as Error;
        let mut current = self.state.lock().map_err(|_| Error::Unavailable)?;
        if !self.known_board_shape || !Self::catalog_is_valid(&current) {
            return Err(Error::Unavailable);
        }
        let index = current
            .query_captures
            .iter()
            .position(|c| c.matches(request))
            .ok_or(Error::IdentityMismatch)?;
        let mut capture = current.query_captures[index].clone();
        let row = current
            .widgets
            .iter()
            .find(|row| row.id == request.widget_id && row.enabled)
            .ok_or(Error::PermissionDenied)?;
        let current_rule = row
            .alert_json
            .as_ref()
            .and_then(|json| serde_json::from_str(json).ok());
        if previous.alert != current_rule {
            return Err(Error::IdentityMismatch);
        }
        if capture.scope(&current).as_ref() != Some(&previous.lifetime)
            || capture.source != previous.attachment
            || capture.displayed_source() != &previous.displayed_source
            || capture.refresh_binding != previous.binding
            || capture.runs.last().map(|r| &r.execution) != previous.last_run.as_ref()
            || capture.runs.iter().any(|r| r.execution == execution)
            || execution == capture.source.execution_id
        {
            return Err(Error::IdentityMismatch);
        }
        let (original, raw, permissions) = self.rename_disk_snapshot(true).map_err(disk_error)?;
        let mut disk = super::super::native_chart_config::verified_document(&raw, &current)
            .map_err(projection_error)?;
        let mut captures: Vec<Box<RawValue>> =
            serde_json::from_str(disk.get("query_captures").ok_or(Error::Unavailable)?.get())
                .map_err(|_| Error::Unavailable)?;
        let entry = captures.get_mut(index).ok_or(Error::IdentityMismatch)?;
        let mut fields =
            super::super::native_chart_config::raw_fields(entry.get()).map_err(|_| Error::Unavailable)?;
        if let RunResult::Succeeded(source) = &result {
            fields.insert(
                "refreshedSource".into(),
                to_raw_value(source).map_err(|_| Error::Unavailable)?,
            );
            fields.insert(
                "refreshBinding".into(),
                to_raw_value(&binding).map_err(|_| Error::Unavailable)?,
            );
            capture.refreshed_source = Some(source.clone());
            capture.refresh_binding = Some(binding);
        }
        if capture.runs.len() == MAX_RUNS {
            capture.runs.remove(0);
        }
        capture.runs.push(RetainedRun {
            execution,
            observed_at_ms: chrono::Utc::now().timestamp_millis(),
            result,
            alert,
        });
        if !capture.is_valid() {
            return Err(Error::IdentityMismatch);
        }
        let mut raw_runs: Vec<Box<RawValue>> = match fields.get("runs") {
            Some(rows) => serde_json::from_str(rows.get()).map_err(|_| Error::Unavailable)?,
            None => Vec::new(),
        };
        if raw_runs.len() == MAX_RUNS {
            raw_runs.remove(0);
        }
        raw_runs.push(
            to_raw_value(capture.runs.last().ok_or(Error::Unavailable)?)
                .map_err(|_| Error::Unavailable)?,
        );
        fields.insert(
            "runs".into(),
            to_raw_value(&raw_runs).map_err(|_| Error::Unavailable)?,
        );
        *entry = to_raw_value(&fields).map_err(|_| Error::Unavailable)?;
        disk.insert(
            "query_captures".into(),
            to_raw_value(&captures).map_err(|_| Error::Unavailable)?,
        );
        self.publish_renamed_document(&original, &raw, &permissions, &disk)
            .map_err(disk_error)?;
        current.query_captures[index] = capture;
        Ok(())
    }
}
