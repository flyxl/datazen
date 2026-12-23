//! Stock Add uses the same hidden-workflow creator as other hosts. Only its
//! final repository operation differs: append precisely its newly minted row,
//! rather than replacing every sibling's persistence record.
use super::*;

pub(crate) struct BoardLease {
    board_id: String,
    singleton_only: bool,
    file: std::fs::File,
    raw: Vec<u8>,
    meta: std::fs::Metadata,
    preflight_writer: Option<writer_gate::Gate>,
}

impl BoardLease {
    pub(crate) fn board_id(&self) -> &str {
        &self.board_id
    }
    pub(crate) fn requires_writer(&self) -> bool {
        !self.singleton_only
    }
}

impl FileDashboardStore {
    pub(crate) fn legacy_chart_board(&self, id: u64) -> Result<String, String> {
        let current = self.state.lock().map_err(|_| "unavailable board")?;
        let mut matches = current
            .widgets
            .iter()
            .filter(|row| widget_ui_id(&row.id) == id);
        let row = matches.next().ok_or_else(|| format!("no widget {id}"))?;
        if matches.next().is_some() {
            return Err("The dashboard report identity is ambiguous.".into());
        }
        if row.view_mode != "chart"
            || current
                .query_captures
                .iter()
                .any(|capture| capture.widget_id == row.id)
            || current
                .pending_query_reports
                .iter()
                .any(|recipe| recipe.widget_id == row.id)
        {
            return Err("This dashboard report has no runnable SQL recipe.".into());
        }
        Ok(row.dashboard_id.clone())
    }

    pub(crate) fn stock_add_lease(&self, board: &str) -> Result<BoardLease, String> {
        if board != DEFAULT_DASHBOARD_ID {
            return Err("unavailable board".into());
        }
        self.exact_stock_add_lease(board, true)
    }

    pub(crate) fn report_add_lease(&self, board: &str) -> Result<BoardLease, String> {
        // Preserve the singleton writer discipline when this is the only board.
        if board == DEFAULT_DASHBOARD_ID && self.native_board().is_ok_and(|board| board.is_some()) {
            return self.stock_add_lease(board);
        }
        self.exact_stock_add_lease(board, false)
    }

    #[cfg(all(target_os = "linux", feature = "native-basic-dashboard-drawer"))]
    pub(crate) fn selected_basic_add_lease(&self, board: &str) -> Result<BoardLease, String> {
        self.exact_stock_add_lease(board, false)
    }

    fn exact_stock_add_lease(
        &self,
        board: &str,
        singleton_only: bool,
    ) -> Result<BoardLease, String> {
        if board.is_empty() || !self.known_board_shape {
            return Err("unavailable board".into());
        }
        let (file, raw, meta) = self
            .rename_disk_snapshot(false)
            .map_err(|_| "unavailable board")?;
        let lease = BoardLease {
            board_id: board.into(),
            singleton_only,
            file,
            raw,
            meta,
            preflight_writer: None,
        };
        self.stock_add_board(&lease)?;
        Ok(lease)
    }

    pub(crate) fn stock_add_board(&self, lease: &BoardLease) -> Result<Dashboard, String> {
        let current = self.state.lock().map_err(|_| "unavailable board")?;
        let (_, raw, meta) = self
            .rename_disk_snapshot(false)
            .map_err(|_| "stale board")?;
        if raw != lease.raw || meta.permissions() != lease.meta.permissions() {
            return Err("stale board".into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if (meta.dev(), meta.ino()) != (lease.meta.dev(), lease.meta.ino()) {
                return Err("stale board".into());
            }
        }
        native_widget_edit::verified(&raw, &current).map_err(|_| "stale board")?;
        if !Self::catalog_is_valid(&current)
            || (lease.singleton_only && Self::native_board_in(&current)?.is_none())
        {
            return Err("unavailable board".into());
        }
        let row = current
            .dashboards
            .iter()
            .find(|b| b.id == lease.board_id && b.enabled)
            .ok_or("unavailable board")?;
        let mut rows: Vec<_> = current
            .widgets
            .iter()
            .filter(|w| w.dashboard_id == lease.board_id)
            .collect();
        rows.sort_by_key(|w| w.sort_order);
        if rows
            .last()
            .is_some_and(|w| w.sort_order.checked_add(1).is_none())
        {
            return Err("board is full".into());
        }
        let widgets = rows
            .into_iter()
            .map(dashboard_rules::widget_from_record)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| "invalid board")?;
        if widgets.iter().any(|w| {
            w.layout
                .y
                .checked_add(w.layout.h)
                .and_then(|n| n.checked_add(4))
                .is_none()
        }) {
            return Err("invalid layout".into());
        }
        Ok(dashboard_rules::dashboard_from_record(row, widgets))
    }

    pub(crate) fn stock_add_hold_writer(&self, lease: &mut BoardLease) -> Result<(), String> {
        // Use the existing nonblocking gate: legacy publishers already hold
        // the state mutex when attempting it, but cannot wait for this lease.
        let writer = writer_gate::Gate::acquire(&self.path).map_err(|e| e.to_string())?;
        self.stock_add_board(lease)?;
        lease.preflight_writer = Some(writer);
        Ok(())
    }

    pub(super) fn stock_add_verify_held_gate(&self, lease: &BoardLease) -> Result<(), String> {
        if !lease.singleton_only && lease.preflight_writer.is_none() {
            return Err("missing board writer".into());
        }
        if let Some(writer) = &lease.preflight_writer {
            writer.verify(&self.path).map_err(|e| e.to_string())?;
            self.stock_add_board(lease)?;
        }
        Ok(())
    }

    pub(super) fn stock_add_append(
        &self,
        lease: &BoardLease,
        board: &Dashboard,
    ) -> Result<(), String> {
        let mut live = self.state.lock().map_err(|_| "unavailable board")?;
        native_widget_edit::verified(&lease.raw, &live).map_err(|_| "stale board")?;
        if !lease.singleton_only && lease.preflight_writer.is_none() {
            return Err("missing board writer".into());
        }
        let board_rows = live
            .widgets
            .iter()
            .filter(|w| w.dashboard_id == lease.board_id);
        if board.id != lease.board_id
            || !live
                .dashboards
                .iter()
                .any(|b| b.id == lease.board_id && b.enabled)
            || board.widgets.len().checked_sub(1) != Some(board_rows.clone().count())
        {
            return Err("wrong board".into());
        }
        let widget = board.widgets.last().ok_or("missing report")?;
        if live.widgets.iter().any(|w| w.id == widget.id) {
            return Err("existing report".into());
        }
        let order = board_rows
            .map(|w| w.sort_order)
            .max()
            .map_or(Some(0), |n| n.checked_add(1))
            .ok_or("board is full")?;
        let row = dashboard_rules::widget_to_record(widget, &board.id, order);
        let disk = native_widget_edit::append_report_row(&lease.raw, "widgets", &row)
            .map_err(|_| "invalid board")?;
        let mut next = live.clone();
        next.widgets.push(row);
        if !Self::catalog_is_valid(&next) {
            return Err("invalid board".into());
        }
        native_widget_edit::verified(disk.get().as_bytes(), &next).map_err(|_| "invalid board")?;
        if let Some(writer) = &lease.preflight_writer {
            self.publish_checked_document_under_gate(
                &lease.file,
                &lease.raw,
                &lease.meta,
                &disk,
                || true,
                writer,
            )
        } else {
            self.publish_checked_document(&lease.file, &lease.raw, &lease.meta, &disk, || true)
        }
        .map_err(|_| "board changed")?;
        *live = next;
        Ok(())
    }
}

/// Only the existing generated hidden recipe participates. This is a
/// persistent presentation projection, not an execution or history grant.
pub(super) fn is_generated_sql_recipe(
    row: &WidgetRecord,
    record: &WorkflowDefinitionRecord,
) -> bool {
    use datazen::workflow::domain::repository::{decode_definition, encode_definition};

    if record.visibility != WorkflowVisibility::DashboardHidden
        || (row.view_mode == "table" && row.title != record.name)
        || uuid::Uuid::parse_str(&row.id).is_err()
        || !record
            .id
            .strip_prefix("dash-wf-")
            .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
        || record.definition_yaml.len() > 4 * 1024 * 1024
    {
        return false;
    }
    let Ok(definition) = decode_definition(&record.definition_yaml) else {
        return false;
    };
    // Unknown YAML fields and added actions must not qualify as a generated report.
    is_generated_sql_definition(&definition)
        && encode_definition(&definition).is_ok_and(|yaml| yaml == record.definition_yaml)
}

pub(crate) fn is_generated_sql_definition(definition: &WorkflowDefinition) -> bool {
    use datazen::dashboard::application::create::hidden_sql_workflow;

    if definition.visibility != WorkflowVisibility::DashboardHidden {
        return false;
    }
    let Some(connection) = definition
        .connection
        .as_deref()
        .filter(|id| !id.trim().is_empty())
    else {
        return false;
    };
    let Some(database) = definition
        .database
        .as_deref()
        .filter(|name| !name.trim().is_empty())
    else {
        return false;
    };
    let [WorkflowStep::Query { sql, .. }] = definition.steps.as_slice() else {
        return false;
    };
    if sql.trim().is_empty() {
        return false;
    }
    let mut expected = hidden_sql_workflow(&definition.id, &definition.name, connection, sql);
    expected.database = Some(database.to_owned());
    use datazen::workflow::domain::repository::encode_definition;
    encode_definition(&expected)
        .ok()
        .zip(encode_definition(definition).ok())
        .is_some_and(|(expected, actual)| expected == actual)
}
