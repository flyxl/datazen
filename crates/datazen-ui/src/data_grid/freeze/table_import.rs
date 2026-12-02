//! Grid context action for the currently loaded writable SQLite table.
use super::{current_menu, Owner};
use crate::{i18n::t, ui::menu::Item, AppState};

pub(crate) fn grid_import_target(
    state: &AppState,
) -> Option<datazen_ui_api::NativeStructureTarget> {
    let owner = Owner::current(state)?;
    if state.grid.read_only_reason().is_some() {
        return None;
    }
    let target = crate::views::navigator_object_structure::sqlite_table_target(
        state,
        "main",
        "main",
        owner.table,
    )?;
    crate::views::native_table_import::available(state, &target).then_some(target)
}

pub(super) fn item(state: &AppState, nonce: u64) -> Option<Item<AppState>> {
    let target = grid_import_target(state)?;
    Some(
        Item::new(t("common.importData")).on_select_tx(move |state: &mut AppState, tx| {
            if !current_menu(state).is_some_and(|menu| menu.nonce == nonce)
                || grid_import_target(state).as_ref() != Some(&target)
            {
                return;
            }
            state.table_freeze.dismiss();
            crate::views::native_table_import::open(
                state,
                target.clone(),
                "data-grid-scroll".into(),
                tx,
            );
        }),
    )
}
