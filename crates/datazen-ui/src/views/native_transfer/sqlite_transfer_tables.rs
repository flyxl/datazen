//! Named choices for the existing SQLite Transfer catalog; choosing never applies data.
use crate::state_def::AppState;
use datazen_ui_api::native_transfer::{TransferChoice, TransferSide};
use rune::{col, tok, El, ScrollSpec};

pub(super) fn mount(state: &AppState, side: TransferSide, theme: tok::Theme) -> Option<El> {
    let (epoch, catalog) = state.native_transfer.sqlite_transfer_catalog_lease(side)?;
    let prefix = side.key();
    let mut options = col()
        .w_full()
        .max_h(96.0)
        .gap(2.0)
        .key(format!("native-transfer-{prefix}-sqlite-table-options"))
        .scroll(ScrollSpec::default());
    for table in &catalog.tables {
        let selected = catalog.choice.table.as_ref() == Some(table);
        let caption = if selected {
            format!("✓ {table}")
        } else {
            table.clone()
        };
        let choice = TransferChoice {
            requested_scope: None,
            connection_id: catalog.choice.connection_id.clone(),
            table: Some(table.clone()),
        };
        let identity = catalog.identity.clone();
        options = options.child(
            super::button(
                format!("native-transfer-{prefix}-pick-table-{table}"),
                caption,
                theme,
                move |s| s.choose_sqlite_transfer_table(side, epoch, &identity, choice.clone()),
            )
            .w_full(),
        );
    }
    Some(options)
}

#[cfg(test)]
mod tests;
