//! Exact, read-only table actions for mounted Native navigator leaves.
use std::rc::Rc;

use datazen_ui_api::{native_sql_close::Owner, NativeStructureTarget};
use rune::{El, PointerPress};

use crate::{
    i18n::t,
    state_def::AppState,
    types::{Section, TableView},
    ui::{kit::kit, menu::{context_menu, Item}},
};

const KEY: &str = "navigator-table-structure";

pub(crate) struct Request {
    target: NativeStructureTarget,
    owner: Owner,
    point: PointerPress,
    lease: Rc<()>,
}

/// Catalog authority shared with the ER entry. It is deliberately independent
/// of the caller's mounted surface and never falls back to a default schema.
pub(crate) fn sqlite_table_target(
    state: &AppState, database: &str, schema: &str, table: &str,
) -> Option<NativeStructureTarget> {
    if table.is_empty() || table.trim() != table || database.is_empty() || database != schema {
        return None;
    }
    let connection = state.desktop_connection.as_ref()?;
    let session = state.navigator_value_search_session_generation?;
    let mut profiles = state.desktop_connections.as_ref()?.iter().filter(|p| &p.id == connection);
    if !profiles.next()?.engine.eq_ignore_ascii_case("sqlite") || profiles.next().is_some() {
        return None;
    }
    let mut found = false;
    for db in &state.desktop_catalog.as_ref()?.databases {
        for candidate in &db.schemas {
            if candidate.views.iter().any(|name| name == table) {
                return None;
            }
            for name in &candidate.tables {
                if name == table {
                    if found || db.name != database || candidate.name != schema {
                        return None;
                    }
                    found = true;
                }
            }
        }
    }
    found.then(|| NativeStructureTarget {
        connection: connection.clone(), session,
        database: database.into(), schema: schema.into(), table: table.into(),
    })
}

fn target(
    state: &AppState, database: &str, schema: &str, table: &str,
) -> Option<(NativeStructureTarget, Owner)> {
    if state.active != Section::Workspace || state.native_kv.is_some()
        || state.connect_loading.is_some() || state.sql_close_request.is_some()
        || state.commit_loading.is_some() || state.grid.is_editing()
        || state.grid.dirty_cells() != 0 || state.edit_preview.blocks_session_close()
        || state.running_close_request.is_some() || state.sql.composition().is_some()
    {
        return None;
    }
    let target = sqlite_table_target(state, database, schema, table)?;
    let owner = state.desktop.native_sql_close_owner()?;
    (owner.connection_id == target.connection && owner.session_generation == target.session)
        .then_some((target, owner))
}

pub(super) fn bind(state: &AppState, database: &str, schema: &str, table: &str, row: El) -> El {
    let Some((shown, owner)) = target(state, database, schema, table) else { return row; };
    row.on_secondary_press(move |state: &mut AppState, point, _| {
        if target(state, &shown.database, &shown.schema, &shown.table)
            .as_ref().is_none_or(|(current, lease)| current != &shown || lease != &owner)
        {
            return;
        }
        state.navigator_connection_menu = None;
        state.navigator_table_structure_menu = Some(Request {
            target: shown.clone(), owner: owner.clone(), point, lease: Rc::new(()),
        });
    })
}

fn current(state: &AppState, request: &Request) -> bool {
    target(state, &request.target.database, &request.target.schema, &request.target.table)
        .as_ref().is_some_and(|(target, owner)| target == &request.target && owner == &request.owner)
}

pub(crate) fn active(state: &AppState) -> bool {
    state.navigator_table_structure_menu.as_ref().is_some_and(|request| current(state, request))
}

pub(crate) fn retire_stale(state: &mut AppState) -> bool {
    if state.navigator_table_structure_menu.is_some() && !active(state) {
        state.navigator_table_structure_menu = None;
        return true;
    }
    false
}

fn consume(state: &mut AppState, lease: &Rc<()>) -> Option<Request> {
    if state.navigator_table_structure_menu.as_ref().is_some_and(|request| Rc::ptr_eq(&request.lease, lease)) {
        state.navigator_table_structure_menu.take()
    } else {
        None
    }
}

fn open(state: &mut AppState, lease: &Rc<()>, view: TableView) {
    let Some(request) = consume(state, lease) else { return; };
    if !current(state, &request) { return; }
    // Both actions use only the existing qualified bound route. It submits
    // scoped rows and structure with the same owner; never a bare table.
    if state.open_bound_table_tab(request.target).is_some() {
        state.table_view = view;
    }
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(request) = state.navigator_table_structure_menu.as_ref() else { return; };
    if !current(state, request) { return; }
    let data = request.lease.clone();
    let structure = request.lease.clone();
    let copy = request.lease.clone();
    let close = request.lease.clone();
    let anchor = rune::el().size(0.0, 0.0).a11y_hidden();
    let _ = context_menu::<AppState>(KEY, anchor, Some(request.point))
        .item(Item::new(t("schemaTree.openTable")).on_select(move |state| {
            open(state, &data, TableView::Data);
        }))
        .item(Item::new(t("schemaTree.openStructure")).on_select(move |state| {
            open(state, &structure, TableView::Columns);
        }))
        .separator()
        .item(Item::new(t("common.copyName")).on_select_tx(move |state, tx| {
            let Some(request) = consume(state, &copy) else { return; };
            if current(state, &request) {
                // The same catalog/physical owner still backs this rendered
                // row. Copy only its displayed (unqualified) table name.
                tx.copy(request.target.table);
            }
        }))
        .on_close(move |state| { let _ = consume(state, &close); })
        .build(kit(dark), layer);
}
