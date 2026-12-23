//! Dashboard authority for assigning a Workflow table run to a specific widget
//! incarnation. Snapshot equality is not a cross-store lock.
use super::{native_chart_config, FileDashboardStore};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Lifetime([u8; 32]);
impl Lifetime {
    pub(super) fn digest(&self) -> [u8; 32] {
        self.0
    }
}

impl FileDashboardStore {
    pub(super) fn workflow_table_lifetime(
        &self,
        board_id: &str,
        widget_id: &str,
        workflow_id: &str,
    ) -> Option<Lifetime> {
        // Formal binding generates a fresh v4 widget ID, not a reusable
        // user-entered identifier. Exclude old/imported noncanonical IDs.
        let uuid = uuid::Uuid::parse_str(widget_id).ok()?;
        if uuid.get_version_num() != 4 || uuid.to_string() != widget_id {
            return None;
        }
        let live = self.state.lock().ok()?;
        if !self.known_board_shape || !Self::catalog_is_valid(&live) {
            return None;
        }
        // An invalid pending SQL binding can never fall back to an unrelated
        // registered Workflow sharing a synthesized or hostile matching ID.
        if live
            .pending_query_reports
            .iter()
            .any(|r| r.widget_id == widget_id)
        {
            return None;
        }
        let (_, raw, _) = self.rename_disk_snapshot(false).ok()?;
        native_chart_config::verified_document(&raw, &live).ok()?;
        let board = live
            .dashboards
            .iter()
            .find(|b| b.id == board_id && b.enabled)?;
        let widget = live.widgets.iter().find(|w| {
            w.id == widget_id
                && w.dashboard_id == board.id
                && w.workflow_id == workflow_id
                && w.enabled
                && w.view_mode == "table"
                && w.refresh_mode == "manual"
                && w.refresh_sec.is_none()
        })?;
        chrono::DateTime::parse_from_rfc3339(&board.created_at).ok()?;
        chrono::DateTime::parse_from_rfc3339(&widget.created_at).ok()?;
        let stamp = serde_json::to_vec(&(
            "datazen-workflow-widget-v1",
            &board.id,
            &board.created_at,
            &widget.id,
            &widget.created_at,
            &widget.workflow_id,
        ))
        .ok()?;
        Some(Lifetime(Sha256::digest(stamp).into()))
    }
}
