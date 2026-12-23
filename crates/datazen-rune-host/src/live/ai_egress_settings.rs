//! Native persistence for the global AI egress safeguard.

use super::LiveAdapter;

impl LiveAdapter {
    pub(super) fn read_ai_strict_egress_preference(&self) -> Result<bool, String> {
        self.settings_document
            .lock()
            .map(|settings| {
                settings
                    .get("aiStrictEgress")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(true)
            })
            .map_err(|_| "Could not read the strict AI egress setting.".to_owned())
    }

    pub(super) fn write_ai_strict_egress_preference(
        &mut self,
        enabled: bool,
    ) -> Result<(), String> {
        self.save_data_browsing_preference(
            "aiStrictEgress",
            serde_json::Value::Bool(enabled),
            "Could not save the strict AI egress setting.",
        )
    }
}
