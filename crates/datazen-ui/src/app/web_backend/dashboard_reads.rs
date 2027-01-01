//! The Dashboard's bound browser reads: a single parse into existing UI types.
use super::*;

fn decode<T: serde::de::DeserializeOwned>(response: Result<JsValue, String>) -> Result<T, String> {
    response.and_then(read_reply_bytes).and_then(|bytes| {
        serde_json::from_slice(&bytes)
            .map_err(|_| "The server returned an invalid dashboard response.".into())
    })
}

fn ids(dashboard: &str, widget: &str, run: Option<&str>) -> Option<JsValue> {
    let argument = Object::new();
    for (key, value) in [
        ("dashboardId", Some(dashboard)),
        ("widgetId", Some(widget)),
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
        self.enqueue_value(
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
        self.enqueue_value(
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
    ) -> bool {
        let Some(argument) = ids(dashboard_id, widget_id, None) else {
            return false;
        };
        self.enqueue_value("listDashboardWidgetLatest", argument, move |response| {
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
        run_id: &str,
    ) -> bool {
        let Some(argument) = ids(dashboard_id, widget_id, Some(run_id)) else {
            return false;
        };
        self.enqueue_value("getDashboardWidgetRun", argument, move |response| {
            Some(AdapterDelivery::DashboardRecordedRun {
                generation,
                result: decode(response),
            })
        });
        true
    }
}
