//! Stock Add uses the same hidden-workflow creator as other hosts. Only its
//! final repository operation differs: append precisely its newly minted row,
//! rather than replacing every sibling's persistence record.
use super::*;

pub(crate) struct BoardLease {
    file: std::fs::File,
    raw: Vec<u8>,
    meta: std::fs::Metadata,
}

impl FileDashboardStore {
    pub(crate) fn stock_add_lease(&self, board: &str) -> Result<BoardLease, String> {
        if board != DEFAULT_DASHBOARD_ID || !self.known_board_shape { return Err("unavailable board".into()); }
        let (file, raw, meta) = self.rename_disk_snapshot(false).map_err(|_| "unavailable board")?;
        let lease = BoardLease { file, raw, meta };
        self.stock_add_board(&lease)?;
        Ok(lease)
    }

    pub(crate) fn stock_add_board(&self, lease: &BoardLease) -> Result<Dashboard,String> {
        let current = self.state.lock().map_err(|_| "unavailable board")?;
        let (_, raw, meta) = self.rename_disk_snapshot(false).map_err(|_| "stale board")?;
        if raw != lease.raw || meta.permissions() != lease.meta.permissions() { return Err("stale board".into()); }
        #[cfg(unix)] {
            use std::os::unix::fs::MetadataExt;
            if (meta.dev(), meta.ino()) != (lease.meta.dev(), lease.meta.ino()) { return Err("stale board".into()); }
        }
        native_widget_edit::verified(&raw, &current).map_err(|_| "stale board")?;
        if !Self::catalog_is_valid(&current) || Self::native_board_in(&current)?.is_none() {
            return Err("unavailable board".into());
        }
        let row = current.dashboards.first().filter(|b| b.enabled).ok_or("disabled board")?;
        let mut rows: Vec<_> = current.widgets.iter().collect();
        rows.sort_by_key(|w| w.sort_order);
        if rows.last().is_some_and(|w| w.sort_order.checked_add(1).is_none()) { return Err("board is full".into()); }
        let widgets = rows.into_iter().map(dashboard_rules::widget_from_record)
            .collect::<Result<Vec<_>,_>>().map_err(|_| "invalid board")?;
        if widgets.iter().any(|w| w.layout.y.checked_add(w.layout.h).and_then(|n| n.checked_add(4)).is_none()) { return Err("invalid layout".into()); }
        Ok(dashboard_rules::dashboard_from_record(row, widgets))
    }

    pub(super) fn stock_add_append(&self, lease: &BoardLease, board: &Dashboard) -> Result<(),String> {
        let mut live = self.state.lock().map_err(|_| "unavailable board")?;
        native_widget_edit::verified(&lease.raw, &live).map_err(|_| "stale board")?;
        if board.id != DEFAULT_DASHBOARD_ID || board.widgets.len().checked_sub(1) != Some(live.widgets.len()) { return Err("wrong board".into()); }
        let widget = board.widgets.last().ok_or("missing report")?;
        if live.widgets.iter().any(|w| w.id == widget.id) { return Err("existing report".into()); }
        let order = live.widgets.iter().map(|w| w.sort_order).max().map_or(Some(0),|n| n.checked_add(1)).ok_or("board is full")?;
        let row = dashboard_rules::widget_to_record(widget, &board.id, order);
        let disk = native_widget_edit::append_report_row(&lease.raw, "widgets", &row).map_err(|_| "invalid board")?;
        let mut next = live.clone();
        next.widgets.push(row);
        if !Self::catalog_is_valid(&next) { return Err("invalid board".into()); }
        native_widget_edit::verified(disk.get().as_bytes(), &next).map_err(|_| "invalid board")?;
        self.publish_checked_document(&lease.file, &lease.raw, &lease.meta, &disk, || true).map_err(|_| "board changed")?;
        *live = next;
        Ok(())
    }
}


/// Only the existing generated hidden recipe participates. This is a
/// persistent presentation projection, not an execution or history grant.
pub(super) fn is_idle_table_recipe(row: &WidgetRecord, record: &WorkflowDefinitionRecord) -> bool {
    use datazen::dashboard::application::create::hidden_sql_workflow;
    use datazen::workflow::domain::repository::{decode_definition, encode_definition};

    if record.visibility != WorkflowVisibility::DashboardHidden
        || row.title != record.name
        || uuid::Uuid::parse_str(&row.id).is_err()
        || !record.id.strip_prefix("dash-wf-").is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
        || record.definition_yaml.len() > 4 * 1024 * 1024
    { return false; }
    let Ok(definition) = decode_definition(&record.definition_yaml) else { return false; };
    let Some(connection) = definition.connection.as_deref().filter(|id| !id.trim().is_empty()) else { return false; };
    let Some(database) = definition.database.as_deref().filter(|name| !name.trim().is_empty()) else { return false; };
    let [WorkflowStep::Query { sql, .. }] = definition.steps.as_slice() else { return false; };
    if sql.trim().is_empty() { return false; }
    let mut expected = hidden_sql_workflow(&record.id, &record.name, connection, sql);
    expected.database = Some(database.to_owned());
    // Preserve exact authored/generated semantics: unknown YAML fields and
    // added actions must not be treated as this narrow report shape.
    encode_definition(&expected).is_ok_and(|yaml| yaml == record.definition_yaml)
}
