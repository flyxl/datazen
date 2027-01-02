//! The Dashboard's bound browser reads: a single parse into existing UI types.
use super::*;

use datazen_ui_api::DashboardReadFailure;

fn decode<T: serde::de::DeserializeOwned>(
    response: Result<JsValue, JsValue>,
) -> Result<T, DashboardReadFailure> {
    let value = response.map_err(|error| {
        if Reflect::get(&error, &"code".into())
            .ok()
            .and_then(|value| value.as_string())
            .as_deref()
            == Some("ConfigRevisionMismatch")
        {
            DashboardReadFailure::Changed
        } else {
            DashboardReadFailure::Unavailable
        }
    })?;
    let bytes = read_reply_bytes(value).map_err(|_| DashboardReadFailure::Unavailable)?;
    serde_json::from_slice(&bytes).map_err(|_| DashboardReadFailure::Unavailable)
}

fn ids(
    dashboard: &str,
    widget: &str,
    workflow: &str,
    revision: &str,
    run: Option<&str>,
) -> Option<JsValue> {
    let argument = Object::new();
    for (key, value) in [
        ("dashboardId", Some(dashboard)),
        ("widgetId", Some(widget)),
        ("workflowId", Some(workflow)),
        ("boardUpdatedAt", Some(revision)),
        ("runId", run),
    ] {
        if let Some(value) = value {
            if value.is_empty()
                || Reflect::set(&argument, &key.into(), &value.into()).ok() != Some(true)
            {
                return None;
            }
        }
    }
    Some(argument.into())
}

impl datazen_ui_api::ports::DashboardPort for WebAdapter {
    fn dashboard_read_only(&self) -> bool {
        true
    }

    fn begin_dashboard_inventory(&mut self, generation: u64) -> bool {
        self.enqueue_raw(
            "listDashboardInventory",
            JsValue::UNDEFINED,
            move |response| {
                Some(AdapterDelivery::DashboardInventory {
                    generation,
                    result: decode(response),
                })
            },
        );
        true
    }

    fn begin_dashboard_snapshot(&mut self, generation: u64, dashboard_id: &str) -> bool {
        self.enqueue_raw(
            "getDashboardSnapshot",
            dashboard_id.into(),
            move |response| {
                Some(AdapterDelivery::DashboardSnapshot {
                    generation,
                    result: decode(response),
                })
            },
        );
        true
    }

    fn begin_dashboard_run_index(
        &mut self,
        generation: u64,
        dashboard_id: &str,
        widget_id: &str,
        workflow_id: &str,
        board_updated_at: &str,
    ) -> bool {
        let Some(argument) = ids(dashboard_id, widget_id, workflow_id, board_updated_at, None)
        else {
            return false;
        };
        self.enqueue_raw("listDashboardWidgetLatest", argument, move |response| {
            Some(AdapterDelivery::DashboardRunIndex {
                generation,
                result: decode(response),
            })
        });
        true
    }

    fn begin_dashboard_recorded_run(
        &mut self,
        generation: u64,
        dashboard_id: &str,
        widget_id: &str,
        workflow_id: &str,
        board_updated_at: &str,
        run_id: &str,
    ) -> bool {
        let Some(argument) = ids(
            dashboard_id,
            widget_id,
            workflow_id,
            board_updated_at,
            Some(run_id),
        ) else {
            return false;
        };
        self.enqueue_raw("getDashboardWidgetRun", argument, move |response| {
            Some(AdapterDelivery::DashboardRecordedRun {
                generation,
                result: decode(response),
            })
        });
        true
    }
}
