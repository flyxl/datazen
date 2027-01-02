use crate::support::catalog::TableMatch;
use std::collections::BTreeMap;

use rune::{el, El, PointerPress, Tx};

use crate::{
    i18n::t,
    types::{Section, TableView},
    ui::{
        kit::kit,
        menu::{context_menu, Entry, Item},
    },
    AppState,
};

const MENU: &str = "table-column-freeze";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct HeaderLease {
    tab: u32,
    session: u32,
    read: u32,
    display: u64,
}

pub(super) struct Owner<'a> {
    pub(super) tab: u32,
    pub(super) session: u32,
    pub(super) connection: &'a str,
    pub(super) table: &'a str,
}

impl<'a> Owner<'a> {
    pub(super) fn read_grid(state: &'a AppState) -> Option<Self> {
        if let Some(owner) = Self::loaded(state) {
            return Some(owner);
        }
        let target = state.selected_bound_table()?;
        let tab = state.tabs.selected()?;
        (state.selected_bound_view()
            && state.bound_structure_is_current(target)
            && state.table.table_read_error.is_none()
            && state.table.active.grid.has_page()
            && state.table.active.grid.table_label() == target.table)
            .then_some(Self {
                tab: tab.id,
                session: target.session,
                connection: &target.connection,
                table: &target.table,
            })
    }

    pub(super) fn active_read_grid(state: &'a AppState) -> Option<Self> {
        (state.active == Section::Workspace && state.table.table_view == TableView::Data)
            .then(|| Self::read_grid(state))
            .flatten()
    }

    pub(super) fn current(state: &'a AppState) -> Option<Self> {
        (state.active == Section::Workspace && state.table.table_view == TableView::Data)
            .then(|| Self::loaded(state))
            .flatten()
    }

    pub(super) fn loaded(state: &'a AppState) -> Option<Self> {
        if state.selected_bound_table().is_some()
            || state.connection.native_kv.is_some()
            || state.schema.er_schema.is_some()
            || state.table.table_read_error.is_some()
            || !state.table.active.grid.has_page()
        {
            return None;
        }
        let tab = state.tabs.selected_table()?;
        if state.table.active.grid.table_label() != tab.title.as_str() {
            return None;
        }
        let connection = state.connection.desktop_connection.as_deref()?;
        if !state.has_file_table_profile() {
            return None;
        }
        TableMatch::OneTable.locate(state.connection.desktop_catalog.as_ref()?, &tab.title)?;
        Some(Self {
            tab: tab.id,
            session: state.connection.navigator_value_search_session_generation?,
            connection,
            table: &tab.title,
        })
    }
}

struct Prefix {
    session: u32,
    connection: String,
    table: String,
    columns: Vec<String>,
    count: u32,
}

struct ClickedCell {
    row: u32,
    raw: u32,
    name: String,
    more_open: bool,
    set_value_open: bool,
    restore_grid: bool,
}

struct Menu {
    lease: HeaderLease,
    nonce: u64,
    column: u32,
    point: PointerPress,
    cell: Option<ClickedCell>,
}

#[derive(Default)]
pub(crate) struct TableFreeze {
    tabs: BTreeMap<u32, Prefix>,
    menu: Option<Menu>,
    nonce: u64,
}

impl TableFreeze {
    pub(super) fn has_popup(&self) -> bool {
        self.menu.is_some()
    }

    pub(crate) fn dismiss(&mut self) {
        self.menu = None;
    }

    pub(crate) fn drop_tab(&mut self, id: u32) {
        self.tabs.remove(&id);
        if self.menu.as_ref().is_some_and(|menu| menu.lease.tab == id) {
            self.dismiss();
        }
    }

    pub(crate) fn clear_session(&mut self) {
        self.tabs.clear();
        self.dismiss();
    }
}

pub(super) fn frozen_columns(state: &AppState) -> Option<u32> {
    let owner = Owner::current(state)?;
    let prefix = state.table.table_freeze.tabs.get(&owner.tab).filter(|entry| {
        entry.session == owner.session
            && entry.connection == owner.connection
            && entry.table == owner.table
    });
    let count = prefix.map_or(0, |entry| {
        let matched = entry
            .columns
            .iter()
            .enumerate()
            .take_while(|(i, name)| state.table.active.grid.column_name(*i as u32) == Some(name.as_str()))
            .count() as u32;
        if matched == entry.columns.len() as u32 {
            entry.count.min(state.table.active.grid.displayed_count())
        } else {
            (0..state.table.active.grid.displayed_count())
                .take_while(|at| {
                    state
                        .table.active.grid
                        .displayed_raw(*at)
                        .is_some_and(|raw| raw < matched)
                })
                .count()
                .min(entry.count as usize) as u32
        }
    });
    Some(count)
}

pub(super) fn header_lease(state: &AppState) -> Option<HeaderLease> {
    make_header_lease(state, Owner::current(state)?)
}

pub(super) fn column_header_lease(state: &AppState) -> Option<HeaderLease> {
    if let Some(lease) = header_lease(state) {
        return Some(lease);
    }
    let target = super::native_column_stats::target(state)?;
    make_header_lease(
        state,
        Owner {
            tab: state.tabs.selected()?.id,
            session: target.session,
            connection: &target.connection,
            table: &target.table,
        },
    )
}

pub(super) fn table_data_resize_lease(state: &AppState) -> Option<HeaderLease> {
    make_header_lease(state, Owner::active_read_grid(state)?)
}

pub(super) fn make_header_lease(state: &AppState, owner: Owner<'_>) -> Option<HeaderLease> {
    if state.connection.connect_loading.is_some()
        || state.table.table_loading.is_some()
        || state.table.commit_loading.is_some()
        || state.table.active.grid.is_editing()
        || state.active_cell_preview().is_some()
    {
        return None;
    }
    Some(HeaderLease {
        tab: owner.tab,
        session: owner.session,
        read: state.table.read_generation,
        display: state.table.active.grid.display_revision(),
    })
}

pub(super) fn open(state: &mut AppState, lease: HeaderLease, column: u32, point: PointerPress) {
    if column_header_lease(state) != Some(lease) || state.table.active.grid.displayed_raw(column).is_none() {
        return;
    }
    state.table.table_freeze.nonce = state.table.table_freeze.nonce.wrapping_add(1);
    state.table.table_freeze.menu = Some(Menu {
        lease,
        nonce: state.table.table_freeze.nonce,
        column,
        point,
        cell: None,
    });
}

pub(super) fn open_cell(
    state: &mut AppState,
    lease: HeaderLease,
    row: u32,
    display: u32,
    raw: u32,
    point: PointerPress,
    restore_grid: bool,
) {
    if header_lease(state) != Some(lease)
        || state.table.active.grid.displayed_raw(display) != Some(raw)
        || !state.table.active.grid.has_loaded_cell(row, raw)
    {
        return;
    }
    let Some(name) = state
        .table.active.grid
        .column_name(raw)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
    else {
        return;
    };
    state.table.table_freeze.nonce = state.table.table_freeze.nonce.wrapping_add(1);
    state.table.table_freeze.menu = Some(Menu {
        lease,
        nonce: state.table.table_freeze.nonce,
        column: display,
        point,
        cell: Some(ClickedCell {
            row,
            raw,
            name,
            more_open: false,
            set_value_open: false,
            restore_grid,
        }),
    });
}

fn current_menu(state: &AppState) -> Option<&Menu> {
    let menu = state.table.table_freeze.menu.as_ref()?;
    if column_header_lease(state) != Some(menu.lease) {
        return None;
    }
    if let Some(cell) = &menu.cell {
        if state.table.active.grid.displayed_raw(menu.column) != Some(cell.raw)
            || !state.table.active.grid.has_loaded_cell(cell.row, cell.raw)
            || state.table.active.grid.column_name(cell.raw) != Some(cell.name.as_str())
        {
            return None;
        }
    }
    Some(menu)
}

pub(crate) fn writable_table(state: &AppState) -> Option<&str> {
    let owner = Owner::current(state)?;
    state
        .table.active.grid
        .read_only_reason()
        .is_none()
        .then_some(owner.table)
}

pub(crate) fn menu_is_current(state: &AppState, nonce: u64) -> bool {
    current_menu(state).is_some_and(|m| m.nonce == nonce)
}

pub(crate) fn blocks_grid_keys(state: &AppState) -> bool {
    current_menu(state).is_some()
}

pub(crate) fn retire_stale_menu(state: &mut AppState) -> bool {
    if state.table.table_freeze.menu.is_some() && current_menu(state).is_none() {
        state.table.table_freeze.dismiss();
        return true;
    }
    false
}

fn apply(state: &mut AppState, nonce: u64, freeze: bool) {
    let Some(menu) = current_menu(state).filter(|menu| menu.nonce == nonce) else {
        return;
    };
    if menu.cell.is_some() {
        return;
    }
    let tab = menu.lease.tab;
    let next_count = if freeze { menu.column + 1 } else { 0 };
    let Some(current) = frozen_columns(state) else {
        return;
    };
    if next_count == current {
        return;
    }
    if next_count == 0 {
        state.table.table_freeze.tabs.remove(&tab);
    } else {
        let Some(owner) = Owner::current(state) else {
            return;
        };
        let Some(last_raw) = state.table.active.grid.displayed_raw(next_count - 1) else {
            return;
        };
        let Some(columns) = (0..=last_raw)
            .map(|column| state.table.active.grid.column_name(column).map(str::to_owned))
            .collect::<Option<Vec<_>>>()
        else {
            return;
        };
        let entry = Prefix {
            session: owner.session,
            connection: owner.connection.to_owned(),
            table: owner.table.to_owned(),
            columns,
            count: next_count,
        };
        state.table.table_freeze.tabs.insert(tab, entry);
    }
}

pub(super) fn open_column_presentation(state: &mut AppState, nonce: u64, tx: &mut Tx) {
    let Some(menu) = current_menu(state).filter(|menu| menu.nonce == nonce) else {
        return;
    };
    let (lease, column) = (menu.lease, menu.column);
    state.table.table_freeze.dismiss();
    super::native_column_presentation::open_from_header(state, lease, column, tx);
}

pub(crate) fn mount_menu(
    state: &AppState,
    dark: bool,
    layer: &mut Vec<El>,
    extra: impl FnOnce(&AppState, u64) -> Option<Item<AppState>>,
) {
    let Some(menu) = current_menu(state) else {
        return;
    };
    let nonce = menu.nonce;
    let mut popup = match &menu.cell {
        Some(cell) => cell_menu(state, menu, cell),
        None => header_menu(state, menu),
    };
    if let Some(item) = extra(state, nonce) {
        popup = popup.item(item);
    }
    let _ = popup
        .on_close(move |state| {
            if state
                .table.table_freeze
                .menu
                .as_ref()
                .is_some_and(|menu| menu.nonce == nonce)
            {
                state.table.table_freeze.dismiss();
            }
        })
        .build(kit(dark), layer);
}

fn current_cell(state: &AppState, nonce: u64) -> Option<&ClickedCell> {
    current_menu(state)
        .filter(|m| m.nonce == nonce)?
        .cell
        .as_ref()
}

fn take_cell(state: &mut AppState, nonce: u64) -> Option<(HeaderLease, u32, ClickedCell)> {
    current_cell(state, nonce)?;
    let menu = state.table.table_freeze.menu.take()?;
    Some((menu.lease, menu.column, menu.cell?))
}

fn set_value(
    nonce: u64,
    label: &str,
    open: fn(&mut AppState, HeaderLease, u32, u32, u64, &mut Tx),
) -> Item<AppState> {
    Item::new(t(label)).on_select_tx(move |state, tx| {
        if let Some((lease, _, cell)) = take_cell(state, nonce) {
            open(state, lease, cell.row, cell.raw, nonce, tx);
        }
    })
}

fn cell_menu(state: &AppState, menu: &Menu, cell: &ClickedCell) -> crate::ui::menu::Menu<AppState> {
    let nonce = menu.nonce;
    let more_open = cell.more_open;
    let copy =
        Item::new(t("dataTable.copyColumnName")).on_select_tx(move |s: &mut AppState, tx| {
            let Some(cell) = current_cell(s, nonce) else {
                return;
            };
            if !more_open {
                return;
            }
            tx.copy(cell.name.clone());
        });
    let more = Item::new(t("dataTable.moreActions"))
        .submenu(vec![Entry::item(copy)], more_open)
        .on_submenu_change(move |s: &mut AppState, open| {
            if menu_is_current(s, nonce) {
                if let Some(cell) = s.table.table_freeze.menu.as_mut().and_then(|m| m.cell.as_mut()) {
                    cell.more_open = open;
                }
            }
        });
    let mut popup = context_menu::<AppState>(
        "table-cell-context",
        el().size(0.0, 0.0).a11y_hidden(),
        Some(menu.point),
    );
    if state.table.active.grid.copy_source_cell(cell.row, cell.raw).is_some() {
        popup = popup.item(Item::new(t("common.copy")).on_select_tx(
            move |s: &mut AppState, tx| {
                let Some(cell) = current_cell(s, nonce) else {
                    return;
                };
                if let Some(value) = s.table.active.grid.copy_source_cell(cell.row, cell.raw) {
                    tx.copy(value);
                }
            },
        ));
    }
    popup = popup.item(more);
    let date_offered = super::date_picker::offered(state, cell.row, cell.raw).is_some();
    let binary_offered = super::binary_load::offered(state, cell.row, cell.raw);
    if date_offered || binary_offered {
        let mut actions = Vec::new();
        if date_offered {
            actions.push(Entry::item(set_value(
                nonce,
                "dataTable.pickDate",
                super::date_picker::open,
            )));
        }
        if binary_offered {
            actions.push(Entry::item(set_value(
                nonce,
                "dataTable.loadBinaryFromFile",
                super::binary_load::open,
            )));
        }
        let set_value = Item::new(t("cellEditor.setValue"))
            .submenu(actions, cell.set_value_open)
            .on_submenu_change(move |s: &mut AppState, open| {
                if menu_is_current(s, nonce) {
                    if let Some(cell) = s.table.table_freeze.menu.as_mut().and_then(|m| m.cell.as_mut()) {
                        cell.set_value_open = open;
                    }
                }
            });
        popup = popup.item(set_value);
    }
    if super::detail::grid_offer(state, cell.row, cell.raw) {
        popup = popup.item(Item::new(t("detail.quickLook")).on_select_tx(
            move |s: &mut AppState, tx| {
                let Some((lease, display, cell)) = take_cell(s, nonce) else {
                    return;
                };
                let (row, raw, restore) = (cell.row, cell.raw, cell.restore_grid);
                super::detail::open_grid_look(s, lease, row, display, raw, restore, tx);
            },
        ));
    }
    if super::native_export::can_context_export(state) {
        popup = popup.item(Item::new(t("export.export")).on_select_tx(move |s: &mut AppState, tx| {
                if !menu_is_current(s,nonce) { return; }
                s.table.table_freeze.dismiss();
                super::native_export::open(s, tx, "data-grid-scroll",
                    crate::components::data_table::data_export_dialog_options::ExportScope::CurrentPage, None);
            }));
    }
    popup
}

fn header_menu(state: &AppState, menu: &Menu) -> crate::ui::menu::Menu<AppState> {
    let nonce = menu.nonce;
    let trigger = el().size(0.0, 0.0).a11y_hidden();
    let mut popup = context_menu::<AppState>(MENU, trigger, Some(menu.point)).min_width(224.0);
    let freeze_count = frozen_columns(state);
    if let Some(count) = freeze_count {
        popup = popup
            .item(
                Item::new(t("dataTable.freezeThrough"))
                    .disabled(count == menu.column + 1)
                    .on_select(move |state| apply(state, nonce, true)),
            )
            .item(
                Item::new(t("dataTable.unfreezeColumns"))
                    .disabled(count == 0)
                    .on_select(move |state| apply(state, nonce, false)),
            );
    }
    let presentation_available = super::native_column_presentation::target(state).is_some();
    if presentation_available {
        if freeze_count.is_some() {
            popup = popup.separator();
        }
        popup = popup.item(super::native_column_presentation::menu_item(nonce));
        popup = popup.separator();
        popup = popup.item(
            Item::new(t("dataTable.columnStats")).on_select_tx(move |state, tx| {
                let Some(menu) = current_menu(state).filter(|menu| menu.nonce == nonce) else {
                    return;
                };
                let (lease, column) = (menu.lease, menu.column);
                state.table.table_freeze.dismiss();
                super::native_column_stats::open(state, lease, column, tx);
            }),
        );
    }
    popup
}

#[cfg(test)]
mod tests;
