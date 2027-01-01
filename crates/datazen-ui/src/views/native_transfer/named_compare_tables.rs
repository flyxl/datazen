//! Literal table selection for the existing SQLite read-only comparisons.
use crate::{native_transfer_state::NativeTool, state_def::AppState};
use datazen_ui_api::native_transfer::{TransferChoice, TransferSide};
use rune::{col, tok, El, ScrollSpec};

pub(super) fn mount(state: &AppState, side: TransferSide, theme: tok::Theme) -> Option<El> {
    let tool = state.native_transfer.tool;
    if tool == NativeTool::Transfer {
        return None;
    }
    let (epoch, catalog) = state
        .native_transfer
        .named_sqlite_catalog_lease(tool, side)?;
    if catalog.tables.is_empty() {
        return None;
    }
    let prefix = side.key();
    let mut options = col()
        .w_full()
        .max_h(96.0)
        .gap(2.0)
        .key(format!("native-compare-{prefix}-table-options"))
        .scroll(ScrollSpec::default());
    for table in &catalog.tables {
        let selected = catalog.choice.table.as_ref() == Some(table);
        let choice = TransferChoice {
            requested_scope: None,
            connection_id: catalog.choice.connection_id.clone(),
            table: Some(table.clone()),
        };
        let caption = if selected {
            format!("✓ {table}")
        } else {
            table.clone()
        };
        let identity = catalog.identity.clone();
        options = options.child(
            super::button(
                format!("native-compare-{prefix}-pick-table-{table}"),
                caption,
                theme,
                move |s| s.choose_named_sqlite_table(tool, side, epoch, &identity, choice.clone()),
            )
            .w_full(),
        );
    }
    Some(options)
}

#[cfg(test)]
mod tests;
