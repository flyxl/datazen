//! One exact-name picker for an already authorized file catalog, shared by all three tools.
use std::{collections::HashSet, rc::Rc};

use crate::{native_transfer_state::NativeTool, state_def::AppState};
use datazen_ui_api::native_transfer::{TransferChoice, TransferSide};
use rune::{col, tok, El, ScrollSpec};

pub(super) fn mount(state: &AppState, side: TransferSide, theme: tok::Theme) -> Option<El> {
    let native = &state.native_transfer;
    let tool = native.tool;
    let (epoch, catalog) = native.named_file_catalog_lease(tool, side)?;
    if catalog.tables.is_empty() {
        return None;
    }
    let (route, list_key) = match tool {
        NativeTool::Transfer => ("native-transfer", "sqlite-table-options"),
        NativeTool::SyncPreview | NativeTool::SchemaDiff => ("native-compare", "table-options"),
    };
    let prefix = format!("{route}-{}", side.key());
    let row_prefix = format!("{prefix}-pick-table-");
    let owner = Rc::new((
        catalog.choice.connection_id.clone(),
        catalog.identity.clone(),
    ));
    let mut options = col()
        .w_full()
        .max_h(96.0)
        .gap(2.0)
        .key(format!("{prefix}-{list_key}"))
        .scroll(ScrollSpec::default());
    // This one leased catalog has one identity. Do not create duplicate
    // controls for an identical literal in it; preserve first-seen order.
    let mut seen = HashSet::with_capacity(catalog.tables.len());
    for table in &catalog.tables {
        if !seen.insert(table.as_str()) {
            continue;
        }
        let selected = catalog.choice.table.as_ref() == Some(table);
        let caption = if selected {
            format!("✓ {table}")
        } else {
            table.clone()
        };
        let mut key = String::with_capacity(row_prefix.len() + table.len());
        key.push_str(&row_prefix);
        key.push_str(table);
        let table = table.clone();
        let owner = Rc::clone(&owner);
        options = options.child(
            super::button(key, caption, theme, move |state| {
                let (connection_id, identity) = owner.as_ref();
                state.choose_named_file_table(
                    tool,
                    side,
                    epoch,
                    identity,
                    TransferChoice {
                        requested_scope: None,
                        connection_id: connection_id.clone(),
                        table: Some(table.clone()),
                    },
                );
            })
            .w_full(),
        );
    }
    Some(options)
}
