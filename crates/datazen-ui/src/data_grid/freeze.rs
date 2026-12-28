//! Live SQLite Table Data column controls. Frozen-column state belongs to the
//! opened table tab; resize widths are persisted presentation settings.
use std::collections::BTreeMap;

use datazen_ui_api::TabKind;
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

mod table_import;

pub(crate) use table_import::grid_import_target;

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
            && state.table_read_error.is_none()
            && state.grid.has_page()
            && state.grid.table_label() == target.table)
            .then_some(Self {
                tab: tab.id,
                session: target.session,
                connection: &target.connection,
                table: &target.table,
            })
    }

    pub(super) fn active_read_grid(state: &'a AppState) -> Option<Self> {
        (state.active == Section::Workspace && state.table_view == TableView::Data)
            .then(|| Self::read_grid(state))
            .flatten()
    }

    pub(super) fn current(state: &'a AppState) -> Option<Self> {
        (state.active == Section::Workspace && state.table_view == TableView::Data)
            .then(|| Self::loaded(state))
            .flatten()
    }

    // Reads may complete while the same tab shows its Structure page. The
    // scoped projection belongs to its data, not to the active sub-view.
    pub(super) fn loaded(state: &'a AppState) -> Option<Self> {
        if state.selected_bound_table().is_some()
            || state.native_kv.is_some()
            || state.er_schema.is_some()
            || state.table_read_error.is_some()
            || !state.grid.has_page()
        {
            return None;
        }
        let tab = state.tabs.selected()?;
        if tab.kind != TabKind::Table || state.grid.table_label() != tab.title.as_str() {
            return None;
        }
        let connection = state.desktop_connection.as_deref()?;
        if !state
            .desktop_connections
            .as_ref()?
            .iter()
            .any(|profile| profile.id == connection && profile.engine == "sqlite")
        {
            return None;
        }
        // SQLite's ordinary table route acts on a bare native table name.
        // Do not infer identity for demos, views or ambiguous catalog entries.
        let matches = state
            .desktop_catalog
            .as_ref()?
            .databases
            .iter()
            .flat_map(|db| &db.schemas)
            .flat_map(|schema| &schema.tables)
            .filter(|table| table.as_str() == tab.title.as_str())
            .take(2)
            .count();
        if matches != 1 {
            return None;
        }
        Some(Self {
            tab: tab.id,
            session: state.navigator_value_search_session_generation?,
            connection,
            table: &tab.title,
        })
    }
}

struct Prefix {
    session: u32,
    connection: String,
    table: String,
    // A raw prefix snapshot guards schema replacement. The count itself
    // always applies to the first N *displayed* columns as in Chromium.
    columns: Vec<String>,
    count: u32,
}

// Cell actions share the table/read/projection ownership of the header popup.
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

// None means the untouched legacy sheet; Some(0) is the new unpinned default.
pub(super) fn frozen_columns(state: &AppState) -> Option<u32> {
    let owner = Owner::current(state)?;
    let prefix = state.table_freeze.tabs.get(&owner.tab).filter(|entry| {
        entry.session == owner.session
            && entry.connection == owner.connection
            && entry.table == owner.table
    });
    let count = prefix.map_or(0, |entry| {
        let matched = entry
            .columns
            .iter()
            .enumerate()
            .take_while(|(i, name)| state.grid.column_name(*i as u32) == Some(name.as_str()))
            .count() as u32;
        if matched == entry.columns.len() as u32 {
            entry.count.min(state.grid.displayed_count())
        } else {
            // The schema, not just the presentation, changed underneath.
            // Do not pin an inserted/reordered identity by stale raw index.
            (0..state.grid.displayed_count())
                .take_while(|at| {
                    state
                        .grid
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

fn make_header_lease(state: &AppState, owner: Owner<'_>) -> Option<HeaderLease> {
    if state.connect_loading.is_some()
        || state.table_loading.is_some()
        || state.commit_loading.is_some()
        || state.grid.is_editing()
        || state.active_cell_preview().is_some()
    {
        return None;
    }
    Some(HeaderLease {
        tab: owner.tab,
        session: owner.session,
        read: state.read_generation,
        display: state.grid.display_revision(),
    })
}

pub(super) fn open(state: &mut AppState, lease: HeaderLease, column: u32, point: PointerPress) {
    if column_header_lease(state) != Some(lease) || state.grid.displayed_raw(column).is_none() {
        return;
    }
    state.table_freeze.nonce = state.table_freeze.nonce.wrapping_add(1);
    state.table_freeze.menu = Some(Menu {
        lease,
        nonce: state.table_freeze.nonce,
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
        || state.grid.displayed_raw(display) != Some(raw)
        || !state.grid.has_loaded_cell(row, raw)
    {
        return;
    }
    let Some(name) = state
        .grid
        .column_name(raw)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
    else {
        return;
    };
    state.table_freeze.nonce = state.table_freeze.nonce.wrapping_add(1);
    state.table_freeze.menu = Some(Menu {
        lease,
        nonce: state.table_freeze.nonce,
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
    let menu = state.table_freeze.menu.as_ref()?;
    if column_header_lease(state) != Some(menu.lease) {
        return None;
    }
    if let Some(cell) = &menu.cell {
        if state.grid.displayed_raw(menu.column) != Some(cell.raw)
            || !state.grid.has_loaded_cell(cell.row, cell.raw)
            || state.grid.column_name(cell.raw) != Some(cell.name.as_str())
        {
            return None;
        }
    }
    Some(menu)
}

pub(crate) fn blocks_grid_keys(state: &AppState) -> bool {
    current_menu(state).is_some()
}

pub(crate) fn retire_stale_menu(state: &mut AppState) -> bool {
    if state.table_freeze.menu.is_some() && current_menu(state).is_none() {
        state.table_freeze.dismiss();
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
        state.table_freeze.tabs.remove(&tab);
    } else {
        let Some(owner) = Owner::current(state) else {
            return;
        };
        let Some(last_raw) = state.grid.displayed_raw(next_count - 1) else {
            return;
        };
        let Some(columns) = (0..=last_raw)
            .map(|column| state.grid.column_name(column).map(str::to_owned))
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
        state.table_freeze.tabs.insert(tab, entry);
    }
}

pub(super) fn open_column_presentation(state: &mut AppState, nonce: u64, tx: &mut Tx) {
    let Some(menu) = current_menu(state).filter(|menu| menu.nonce == nonce) else {
        return;
    };
    let (lease, column) = (menu.lease, menu.column);
    state.table_freeze.dismiss();
    super::native_column_presentation::open_from_header(state, lease, column, tx);
}

pub(crate) fn mount_menu(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(menu) = current_menu(state) else {
        return;
    };
    if let Some(cell) = &menu.cell {
        let nonce = menu.nonce;
        // Rune Kit closes the submenu before dispatching its leaf action.
        // Capture visibility here, but validate the live menu and cell on dispatch.
        let more_open = cell.more_open;
        let copy =
            Item::new(t("dataTable.copyColumnName")).on_select_tx(move |s: &mut AppState, tx| {
                let Some(cell) = current_menu(s)
                    .filter(|m| m.nonce == nonce)
                    .and_then(|m| m.cell.as_ref())
                else {
                    return;
                };
                if !more_open {
                    return;
                }
                // Exact name from the loaded page, never a focus coordinate, rendered label or value.
                tx.copy(cell.name.clone());
            });
        let more = Item::new(t("dataTable.moreActions"))
            .submenu(vec![Entry::item(copy)], more_open)
            .on_submenu_change(move |s: &mut AppState, open| {
                if current_menu(s).is_some_and(|m| m.nonce == nonce) {
                    if let Some(cell) = s.table_freeze.menu.as_mut().and_then(|m| m.cell.as_mut()) {
                        cell.more_open = open;
                    }
                }
            });
        let mut popup = context_menu::<AppState>(
            "table-cell-context",
            el().size(0.0, 0.0).a11y_hidden(),
            Some(menu.point),
        );
        if state.grid.copy_source_cell(cell.row, cell.raw).is_some() {
            popup = popup.item(Item::new(t("common.copy")).on_select_tx(
                move |s: &mut AppState, tx| {
                    let Some(cell) = current_menu(s)
                        .filter(|m| m.nonce == nonce)
                        .and_then(|m| m.cell.as_ref())
                    else {
                        return;
                    };
                    if let Some(value) = s.grid.copy_source_cell(cell.row, cell.raw) {
                        tx.copy(value);
                    }
                },
            ));
        }
        popup = popup.item(more);
        let date_offered = super::date_picker::offered(state, cell.row, cell.raw).is_some();
        let binary_offered = super::binary_load::offered(state, cell.row, cell.raw);
        if date_offered || binary_offered {
            let pick_date =
                Item::new(t("dataTable.pickDate")).on_select_tx(move |s: &mut AppState, tx| {
                    let Some(menu) = current_menu(s).filter(|m| m.nonce == nonce) else {
                        return;
                    };
                    let Some(cell) = menu.cell.as_ref() else {
                        return;
                    };
                    let (lease, row, column) = (menu.lease, cell.row, cell.raw);
                    s.table_freeze.dismiss();
                    super::date_picker::open(s, lease, row, column, nonce, tx);
                });
            let load_binary = Item::new(t("dataTable.loadBinaryFromFile")).on_select_tx(
                move |s: &mut AppState, tx| {
                    let Some(menu) = current_menu(s).filter(|m| m.nonce == nonce) else {
                        return;
                    };
                    let Some(cell) = menu.cell.as_ref() else {
                        return;
                    };
                    let (lease, row, column) = (menu.lease, cell.row, cell.raw);
                    s.table_freeze.dismiss();
                    super::binary_load::open(s, lease, row, column, nonce, tx);
                },
            );
            let actions = [(date_offered, pick_date), (binary_offered, load_binary)]
                .into_iter()
                .filter_map(|(offered, item)| offered.then(|| Entry::item(item)))
                .collect();
            let set_value = Item::new(t("cellEditor.setValue"))
                .submenu(actions, cell.set_value_open)
                .on_submenu_change(move |s: &mut AppState, open| {
                    if current_menu(s).is_some_and(|m| m.nonce == nonce) {
                        if let Some(cell) =
                            s.table_freeze.menu.as_mut().and_then(|m| m.cell.as_mut())
                        {
                            cell.set_value_open = open;
                        }
                    }
                });
            popup = popup.item(set_value);
        }
        if super::detail::grid_offer(state, cell.row, cell.raw) {
            popup = popup.item(Item::new(t("detail.quickLook")).on_select_tx(
                move |s: &mut AppState, tx| {
                    let Some(menu) = current_menu(s).filter(|m| m.nonce == nonce) else {
                        return;
                    };
                    let Some(cell) = &menu.cell else {
                        return;
                    };
                    let (lease, row, display, raw, restore) = (
                        menu.lease,
                        cell.row,
                        menu.column,
                        cell.raw,
                        cell.restore_grid,
                    );
                    s.table_freeze.dismiss();
                    super::detail::open_grid_look(s, lease, row, display, raw, restore, tx);
                },
            ));
        }
        if super::native_export::can_context_export(state) {
            popup = popup.item(Item::new(t("export.export")).on_select_tx(move |s: &mut AppState, tx| {
                if current_menu(s).is_none_or(|m| m.nonce != nonce) { return; }
                s.table_freeze.dismiss();
                super::native_export::open(s, tx, "data-grid-scroll",
                    crate::components::data_table::data_export_dialog_options::ExportScope::CurrentPage, None);
            }));
        }
        if let Some(import) = table_import::item(state, nonce) {
            popup = popup.item(import);
        }
        let _ = popup
            .on_close(move |s: &mut AppState| {
                if s.table_freeze
                    .menu
                    .as_ref()
                    .is_some_and(|m| m.nonce == nonce)
                {
                    s.table_freeze.dismiss();
                }
            })
            .build(kit(dark), layer);
        return;
    }
    let nonce = menu.nonce;
    // Use the real window overlay/menu wrapper: outside click, arrow keys,
    // Escape, flipping at the edge and disabled item semantics are shared.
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
                state.table_freeze.dismiss();
                super::native_column_stats::open(state, lease, column, tx);
            }),
        );
    }
    if let Some(import) = table_import::item(state, nonce) {
        popup = popup.item(import);
    }
    let _ = popup
        .on_close(move |state| {
            if state
                .table_freeze
                .menu
                .as_ref()
                .is_some_and(|menu| menu.nonce == nonce)
            {
                state.table_freeze.dismiss();
            }
        })
        .build(kit(dark), layer);
}

#[cfg(test)]
mod tests {
    use datazen_ui_api::{
        AdapterJob, Catalog, ColumnFilter, ColumnSort, ConnectionProfile, DatabaseNode,
        DesktopAdapter, SchemaNode, TablePage,
    };
    use std::{cell::RefCell, rc::Rc};

    use super::*;

    fn customer_table() -> AppState {
        customer_table_with_copy_data(false)
    }

    fn customer_table_with_copy_data(typed: bool) -> AppState {
        let mut state = AppState::default();
        state.active = Section::Workspace;
        state.desktop_connection = Some("profile".into());
        state.navigator_value_search_session_generation = Some(10);
        state.desktop_connections = Some(vec![ConnectionProfile {
            id: "profile".into(),
            name: "Fixture".into(),
            engine: "sqlite".into(),
            host: None,
        }]);
        state.desktop_catalog = Some(Catalog {
            databases: vec![DatabaseNode {
                name: "fixture".into(),
                schemas: vec![SchemaNode {
                    name: "main".into(),
                    tables: vec!["customers".into()],
                    views: Vec::new(),
                }],
            }],
        });
        state.tabs.open(TabKind::Table, "customers").unwrap();
        let page = TablePage {
            table: "customers".into(),
            columns: vec!["id".into(), "first name".into(), "分数".into()],
            rows: vec![vec!["1".into(), "Ana".into(), "7".into()]],
            page: 0,
            page_size: 25,
            total_rows: 1,
            sort: None,
            filter: None,
            primary_key: vec!["id".into()],
            read_only: None,
        };
        if typed {
            use datazen_ui_api::{NativeCellCopyKind::*, NativeTablePage, NativeTableRowCount};
            let mut page = page;
            page.rows = vec![
                vec!["1".into(), "  完整\tvalue\nend ".into(), "".into()],
                vec!["2".into(), "".into(), "\u{fffd}".into()],
            ];
            page.total_rows = 2;
            state.grid.load_native_table_page(&NativeTablePage {
                applied_plan: None,
                page,
                column_types: vec![],
                bounded_offset: false,
                row_count: NativeTableRowCount::Exact(2),
                cell_copy_kinds: vec![
                    vec![Unsupported, Text, Null],
                    vec![Unsupported, Text, Unsupported],
                ],
            });
        } else {
            state.grid.load_page(&page);
        }
        state.grid.select(0, 1);
        state
    }

    struct PreviewOnly(Rc<RefCell<Vec<AdapterJob>>>);

    impl DesktopAdapter for PreviewOnly {
        fn supports_native_table_transactions(&self) -> bool {
            true
        }
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(vec![])
        }
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            panic!("filter preview must not read rows")
        }
        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("filter preview must not write")
        }
        fn begin_job(&mut self, job: AdapterJob) -> bool {
            // Accepting an editable page also probes the transaction state.
            if matches!(
                job,
                AdapterJob::TableTransaction {
                    operation: datazen_ui_api::native_table_transaction::Operation::Refresh,
                    ..
                }
            ) {
                return false;
            }
            assert!(matches!(job, AdapterJob::PreviewTableRead { .. }));
            self.0.borrow_mut().push(job);
            true
        }
    }

    fn filter_table() -> (AppState, Rc<RefCell<Vec<AdapterJob>>>) {
        let mut state = customer_table();
        let jobs = Rc::new(RefCell::new(Vec::new()));
        state.desktop = Box::new(PreviewOnly(jobs.clone()));
        (state, jobs)
    }

    fn click(rt: &mut rune::Runtime<AppState>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        // Process the press first so settle_all also sees newly inserted controls.
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(0.0);
    }

    #[test]
    fn raw_predicate_preview_enqueues_metadata_only_and_keeps_real_read_generation() {
        use datazen_ui_api::{
            AdapterDelivery, NativeAppliedTablePlan, NativeTablePage, NativeTablePlanCount,
            NativeTableRowCount,
        };
        use rune::{Env, Key, KeyEvent, Mods, Runtime};
        let (mut s, jobs) = filter_table();
        let generation = s.read_generation;
        s.deliver_host_job(AdapterDelivery::NativeTablePage {
            generation,
            page: Ok(NativeTablePage {
                page: TablePage {
                    table: "customers".into(),
                    columns: vec!["id".into()],
                    rows: vec![vec!["1".into()]],
                    page: 0,
                    page_size: 25,
                    total_rows: 1,
                    sort: None,
                    filter: None,
                    primary_key: vec!["id".into()],
                    read_only: None,
                },
                row_count: NativeTableRowCount::Exact(1),
                bounded_offset: false,
                applied_plan: Some(NativeAppliedTablePlan {
                    data_sql: "SELECT id FROM customers".into(),
                    count_sql: None,
                    exact_count_sql: "SELECT COUNT(*) FROM customers".into(),
                    count_kind: NativeTablePlanCount::Exact,
                }),
                column_types: vec![],
                cell_copy_kinds: vec![],
            }),
        });
        let mut rt = Runtime::new(
            s,
            crate::view,
            (960.0, 640.0),
            Env {
                system_dark: false,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        click(&mut rt, "table-filter-toggle");
        click(&mut rt, "filter-mode-rawSql");
        click(&mut rt, "raw-where-input");
        rt.key(KeyEvent {
            key: Key::Text("id >= 2".into()),
            mods: Mods::default(),
        });
        rt.frame(0.0);
        assert!(jobs.borrow().is_empty(), "typing enqueues no host work");
        click(&mut rt, "raw-where-preview");
        assert!(matches!(&jobs.borrow()[..], [AdapterJob::PreviewTableRead {
            raw_preview: Some(raw), filter: None, structured, ..
        }] if raw == "id >= 2" && structured.is_empty()));
        assert_eq!(rt.state.read_generation, generation);
        assert!(
            rt.state.table_loading.is_none() && rt.state.effective_structured_filter().is_empty()
        );
        assert!(rt.find("filter-sql-preview-loading").is_some());
    }

    #[test]
    fn filter_any_column_typing_and_mode_switch_do_not_enqueue_a_table_read() {
        use rune::{Env, Key, KeyEvent, Mods, Runtime};
        let (s, jobs) = filter_table();
        let generation = s.read_generation;
        let mut rt = Runtime::new(
            s,
            crate::view,
            (960.0, 640.0),
            Env {
                system_dark: false,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        click(&mut rt, "table-filter-toggle");
        click(&mut rt, "filter-mode-anyColumn");
        click(&mut rt, "any-column-input");
        rt.key(KeyEvent {
            key: Key::Text("a%_b".into()),
            mods: Mods::default(),
        });
        rt.frame(0.0);
        assert_eq!(
            rt.state.grid.filter_editor_host.any_column_edit.text,
            "a%_b"
        );
        click(&mut rt, "filter-mode-structured");
        assert!(rt.state.effective_structured_filter().is_empty());
        assert_eq!(rt.state.read_generation, generation);
        assert!(rt.state.table_loading.is_none());
        assert!(
            jobs.borrow().is_empty(),
            "draft changes do not request a preview"
        );
    }

    #[test]
    fn filter_global_and_explicit_draft_changes_do_not_enqueue_a_table_read() {
        use datazen_ui_api::{
            FilterCondition,
            FilterConnector::{And, Or},
            FilterOperator,
        };
        use rune::{Env, Runtime};

        let (mut s, jobs) = filter_table();
        s.structured_logic = Or;
        s.structured_filter = ["1", "2", "3"]
            .into_iter()
            .map(|value| FilterCondition {
                column: "id".into(),
                operator: FilterOperator::Contains,
                value: Some(value.into()),
                connector: None,
            })
            .collect();
        let original = s.effective_structured_filter();
        let generation = s.read_generation;
        let mut rt = Runtime::new(
            s,
            crate::view,
            (960.0, 640.0),
            Env {
                system_dark: false,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        click(&mut rt, "table-filter-toggle");
        click(&mut rt, "filter-logic-and");
        assert_eq!(rt.state.grid.filter_draft_logic, And);
        click(&mut rt, "filter-condition-and-0"); // selecting inherited AND makes it explicit
        assert_eq!(rt.state.grid.filter_extra[0].connector, Some(And));
        assert_eq!(rt.state.grid.filter_extra[1].connector, None);
        // Reset takes Add's former position. Inspect the actual pointer target
        // once the new controls have been laid out.
        let reset = "filter-connector-reset";
        let (x, y) = rt.find(reset).expect("explicit logic offers a reset");
        let hit = rt.element_at_with(x, y, rune::Pick::new().interactive(true));
        assert_eq!(
            hit.as_ref().and_then(|el| el.key()),
            Some(reset),
            "expected a clickable reset at {:?}, hit {hit:?}",
            rt.presented(reset)
        );
        click(&mut rt, reset);
        assert!(rt
            .state
            .grid
            .filter_extra
            .iter()
            .all(|r| r.connector.is_none()));
        assert_eq!(rt.state.grid.filter_draft_logic, And);
        assert_eq!(rt.state.structured_logic, Or);
        assert_eq!(rt.state.effective_structured_filter(), original);
        assert_eq!(
            rt.state.read_generation, generation,
            "draft actions cannot enqueue a page read"
        );
        assert!(rt.state.table_loading.is_none());
        assert!(
            jobs.borrow().is_empty(),
            "draft changes do not request a preview"
        );
    }

    #[test]
    fn filter_sql_uses_only_an_accepted_owned_read_through_the_mounted_table() {
        use datazen_ui_api::{
            AdapterDelivery, NativeAppliedTablePlan, NativeTablePage, NativeTablePlanCount,
            NativeTableRowCount,
        };
        use rune::{Env, Key, KeyEvent, Mods, Runtime};
        fn deliver(s: &mut AppState, value: Option<&str>, data_sql: &str) {
            let filter = value.map(|v| ColumnFilter {
                column: "id".into(),
                contains: v.into(),
            });
            s.filter = filter.clone();
            s.read_generation += 1;
            s.deliver_host_job(AdapterDelivery::NativeTablePage {
                generation: s.read_generation,
                page: Ok(NativeTablePage {
                    page: TablePage {
                        table: "customers".into(),
                        columns: vec!["id".into()],
                        rows: vec![vec!["1".into()]],
                        page: 0,
                        page_size: 25,
                        total_rows: 1,
                        sort: None,
                        filter,
                        primary_key: vec!["id".into()],
                        read_only: None,
                    },
                    row_count: NativeTableRowCount::Exact(1),
                    bounded_offset: false,
                    applied_plan: Some(NativeAppliedTablePlan {
                        data_sql: data_sql.into(),
                        count_sql: None,
                        exact_count_sql: "SELECT COUNT(*) FROM customers".into(),
                        count_kind: NativeTablePlanCount::Exact,
                    }),
                    column_types: vec![],
                    cell_copy_kinds: vec![],
                }),
            });
        }
        fn visible_rect(rt: &Runtime<AppState>, key: &str) -> [f32; 4] {
            rt.elements()
                .into_iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("missing {key}"))
                .rect
        }
        for (dark, size) in [(false, (1440.0, 900.0)), (true, (960.0, 640.0))] {
            let (mut s, _) = filter_table();
            let unfiltered = "SELECT id FROM customers LIMIT 25";
            let a = "SELECT id FROM customers WHERE id LIKE '%甲%'";
            let b = "SELECT id FROM customers WHERE id LIKE '%乙%'";
            deliver(&mut s, None, unfiltered);
            let mut rt = Runtime::new(
                s,
                crate::view,
                size,
                Env {
                    system_dark: dark,
                    scale: 1.0,
                },
            );
            let clip = rune::clipboard::memory();
            rt.use_clipboard(&clip);
            rt.frame(0.0);
            assert!(
                rt.find("filter-preview-sql").is_none(),
                "manual editor starts collapsed"
            );
            click(&mut rt, "table-filter-toggle");
            for (filter, sql) in [(None, unfiltered), (Some("甲"), a), (Some("乙"), b)] {
                if filter.is_some() {
                    deliver(&mut rt.state, filter, sql);
                }
                // A pending text edit must not leak into the accepted SQL.
                rt.state.grid.filter_panel_value.text = "未提交".into();
                rt.invalidate();
                rt.frame(0.0);
                click(&mut rt, "filter-preview-sql");
                let [x, y, w, h] = visible_rect(&rt, "filter-sql-preview-loading-region");
                let [tx, ty, tw, th] = visible_rect(&rt, "filter-sql-preview-loading");
                let [body_x, _, body_w, _] = visible_rect(&rt, "filter-sql-preview-statements");
                assert!(w > 300.0 && (x - body_x).abs() <= 1.0 && (w - body_w).abs() <= 1.0);
                assert!(
                    (x + w / 2.0 - (tx + tw / 2.0)).abs() <= 1.0,
                    "centered pending text"
                );
                assert!(
                    ty - y >= 31.0 && y + h - (ty + th) >= 31.0,
                    "32px above and below"
                );
                let before = clip.text();
                click(&mut rt, "filter-sql-preview-copy");
                assert_eq!(clip.text(), before, "pending Copy cannot change clipboard");
                let epoch = rt.state.filter_sql_request_id;
                rt.state
                    .deliver_host_job(AdapterDelivery::TableReadPreview {
                        epoch: epoch - 1,
                        result: Err("stale result".into()),
                    });
                assert!(rt.state.grid.filter_sql_result.is_none());
                rt.state
                    .deliver_host_job(AdapterDelivery::TableReadPreview {
                        epoch,
                        result: Ok(NativeAppliedTablePlan {
                            data_sql: sql.into(),
                            count_sql: None,
                            exact_count_sql: "SELECT COUNT(*) FROM customers".into(),
                            count_kind: NativeTablePlanCount::Exact,
                        }),
                    });
                rt.invalidate();
                rt.frame(0.0);
                assert!(rt
                    .elements()
                    .iter()
                    .all(|e| e.exiting
                        || e.key.as_deref() != Some("filter-sql-preview-loading-region")));
                assert!(rt
                    .elements()
                    .iter()
                    .any(|e| e.key.as_deref() == Some("filter-sql-preview-data-text")
                        && e.text.as_deref() == Some(sql)));
                click(&mut rt, "filter-sql-preview-copy");
                let expected = format!(
                    "-- {}\n{sql}\n\n-- {}\nSELECT COUNT(*) FROM customers",
                    t("filter.previewSqlData"),
                    t("filter.previewSqlExactCount")
                );
                assert_eq!(
                    clip.text().as_deref().map(String::as_str),
                    Some(expected.as_str())
                );
                rt.key(KeyEvent {
                    key: Key::Escape,
                    mods: Mods::default(),
                });
                rt.settle_all();
                rt.frame(0.0);
                assert!(!super::super::filter_sql::blocks_grid_keys(&rt.state));
                assert!(rt.elements().iter().any(|e| !e.exiting
                    && e.focused
                    && e.key.as_deref() == Some("filter-preview-sql")));
            }
            click(&mut rt, "filter-preview-sql");
            let epoch = rt.state.filter_sql_request_id;
            rt.state
                .deliver_host_job(AdapterDelivery::TableReadPreview {
                    epoch,
                    result: Err("synthetic schema unavailable".into()),
                });
            rt.invalidate();
            rt.frame(0.0);
            assert!(rt.find("filter-sql-preview-error").is_some());
            assert!(rt.elements().iter().all(
                |e| e.exiting || e.key.as_deref() != Some("filter-sql-preview-loading-region")
            ));
            let before = clip.text();
            click(&mut rt, "filter-sql-preview-copy");
            assert_eq!(clip.text(), before, "failed Copy cannot change clipboard");
            rt.state.read_generation += 1; // a sort/page reload superseded this snapshot
            assert!(super::super::filter_sql::retire_stale(&mut rt.state, 0.0));
            rt.invalidate();
            rt.frame(0.0);
            click(&mut rt, "filter-preview-sql");
            assert!(!super::super::filter_sql::blocks_grid_keys(&rt.state));
            assert!(rt.state.grid.filter_sql_menu.is_none());
        }
    }

    #[test]
    fn action_is_bound_to_the_open_popup_and_keeps_raw_prefix_and_selection() {
        let mut state = customer_table();
        let lease = header_lease(&state).unwrap();
        let point = PointerPress { x: 20.0, y: 30.0 };
        assert_eq!(frozen_columns(&state), Some(0));
        open(&mut state, lease, 0, point);
        let superseded = state.table_freeze.nonce;
        open(&mut state, lease, 1, point);
        let current = state.table_freeze.nonce;
        apply(&mut state, superseded, true);
        assert_eq!(frozen_columns(&state), Some(0));
        apply(&mut state, current, true);
        assert_eq!(frozen_columns(&state), Some(2));
        assert_eq!(state.grid.focus(), (0, 1));
        assert_eq!(state.grid.copy_tsv(), "Ana");
        assert_eq!(state.grid.dirty_cells(), 0);
        assert_eq!(
            state.table_freeze.tabs[&lease.tab].columns,
            ["id", "first name"]
        );

        // Sorting/page loads keep the same table/tab owner but invalidate
        // a menu that referred to the previous page.
        state.next_read_generation();
        apply(&mut state, current, false);
        assert_eq!(frozen_columns(&state), Some(2));
        assert!(current_menu(&state).is_none());

        let same_name = state.tabs.open(TabKind::Table, "customers").unwrap();
        assert_eq!(frozen_columns(&state), Some(0));
        open(&mut state, lease, 1, point);
        assert!(!blocks_grid_keys(&state));
        assert!(state.tabs.close(same_name));
        assert_eq!(frozen_columns(&state), Some(2));
        state.navigator_value_search_session_generation = Some(11);
        assert_eq!(frozen_columns(&state), Some(0));
    }

    #[test]
    fn visibility_changes_remap_the_displayed_prefix_and_invalidate_old_header_actions() {
        let mut state = customer_table();
        let lease = header_lease(&state).unwrap();
        let point = PointerPress { x: 20.0, y: 30.0 };
        open(&mut state, lease, 1, point);
        let nonce = state.table_freeze.nonce;
        apply(&mut state, nonce, true);
        assert_eq!(frozen_columns(&state), Some(2));

        state
            .grid
            .set_displayed_columns(Some(&["first name".into(), "分数".into()]));
        assert_eq!(state.grid.displayed_raw(0), Some(1));
        assert_eq!(state.grid.displayed_raw(1), Some(2));
        assert_eq!(frozen_columns(&state), Some(2));
        apply(&mut state, nonce, false);
        assert_eq!(
            frozen_columns(&state),
            Some(2),
            "old viewport menu cannot unfreeze"
        );
        state.grid.set_displayed_columns(Some(&[]));
        assert_eq!(frozen_columns(&state), Some(0));
        state.grid.set_displayed_columns(None);
        assert_eq!(
            frozen_columns(&state),
            Some(2),
            "zero displayed was not a reset"
        );
    }

    #[test]
    fn scope_rejects_inline_edits_loading_and_out_of_scope_routes() {
        let mut state = customer_table();
        let lease = header_lease(&state).unwrap();
        let point = PointerPress { x: 20.0, y: 30.0 };
        state.grid.begin_edit();
        assert!(state.grid.is_editing());
        open(&mut state, lease, 1, point);
        assert!(current_menu(&state).is_none());
        state.grid.cancel_edit();
        state.table_loading = Some(1);
        open(&mut state, lease, 1, point);
        assert!(current_menu(&state).is_none());
        state.table_loading = None;
        open(&mut state, lease, 1, point);
        state.table_view = TableView::Ddl;
        assert!(retire_stale_menu(&mut state));
        assert_eq!(frozen_columns(&state), None);
        state.table_view = TableView::Data;
        state.desktop_connections.as_mut().unwrap()[0].engine = "postgresql".into();
        assert!(header_lease(&state).is_none());
    }
    #[test]
    fn genuine_cell_menu_copies_clicked_raw_column_not_focused_cell_or_visible_position() {
        use rune::{Env, Runtime};
        let mut state = customer_table();
        state
            .grid
            .set_displayed_columns(Some(&["first name".into(), "分数".into()]));
        let clipboard = rune::clipboard::memory();
        let mut rt = Runtime::new(
            state,
            crate::view,
            (1440.0, 900.0),
            Env {
                system_dark: false,
                scale: 1.0,
            },
        );
        rt.use_clipboard(&clipboard);
        rt.frame(0.0);
        let secondary = |rt: &mut Runtime<AppState>, key: &str| {
            let (x, y) = rt.find(key).expect("mounted cell");
            rt.secondary_down(x, y);
            rt.secondary_up(x, y);
            rt.settle_all();
            rt.frame(0.0);
        };
        let click = |rt: &mut Runtime<AppState>, key: &str| {
            let (x, y) = rt.find(key).expect("mounted menu");
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.settle_all();
            rt.frame(0.0);
        };
        let original = rt.state.grid.focus();
        secondary(&mut rt, "cell-0-2");
        click(&mut rt, "table-cell-context-item0");
        click(&mut rt, "table-cell-context-item0-sub-item0");
        assert_eq!(
            clipboard.text().as_deref().map(String::as_str),
            Some("分数")
        );
        assert_eq!(rt.state.grid.focus(), original);
        assert_eq!(rt.state.grid.dirty_cells(), 0);
        assert_eq!(rt.state.grid.copy_tsv(), "Ana");
        assert!(!blocks_grid_keys(&rt.state));
        // A late release from the old submenu cannot copy or dismiss a replacement.
        secondary(&mut rt, "cell-0-1");
        click(&mut rt, "table-cell-context-item0");
        let (x, y) = rt.find("table-cell-context-item0-sub-item0").unwrap();
        rt.pointer_down(x, y);
        let menu = current_menu(&rt.state).unwrap();
        let (lease, point, nonce) = (menu.lease, menu.point, menu.nonce);
        open_cell(&mut rt.state, lease, 0, 0, 1, point, false);
        let replacement = current_menu(&rt.state).unwrap().nonce;
        assert_ne!(replacement, nonce);
        rt.pointer_up(x, y);
        assert_eq!(current_menu(&rt.state).unwrap().nonce, replacement);
        assert_eq!(
            clipboard.text().as_deref().map(String::as_str),
            Some("分数")
        );

        // Changed projection retires the menu even if another name now occupies its screen position.
        rt.state
            .grid
            .set_displayed_columns(Some(&["id".into(), "分数".into()]));
        assert!(retire_stale_menu(&mut rt.state));
        rt.frame(0.0);
        assert!(!blocks_grid_keys(&rt.state));
        assert_eq!(
            clipboard.text().as_deref().map(String::as_str),
            Some("分数")
        );
        let lease = header_lease(&rt.state).unwrap();
        open_cell(
            &mut rt.state,
            lease,
            999,
            0,
            0,
            PointerPress { x: 0., y: 0. },
            false,
        );
        assert!(
            current_menu(&rt.state).is_none(),
            "empty tail is never a data cell"
        );
    }

    #[test]
    fn binary_detail_keeps_exact_bytes_and_retires_on_real_poll_projection() {
        use datazen_ui_api::{
            NativeCellCopyKind::{BinaryPreview, Scalar, Text},
            NativeTablePage, NativeTableRowCount,
        };
        use rune::{Env, Runtime};
        let mut state = customer_table();
        state.save_builtin_language("en");
        state.grid.load_native_table_page(&NativeTablePage {
            page: TablePage {
                table: "customers".into(),
                columns: vec!["id".into(), "payload".into(), "memo".into()],
                // A deliberately nonauthoritative display surrogate cannot power the modal.
                rows: vec![vec!["1".into(), "[0,128,255]".into(), "sibling".into()]],
                page: 0,
                page_size: 25,
                total_rows: 1,
                sort: None,
                filter: None,
                primary_key: vec!["id".into()],
                read_only: None,
            },
            column_types: vec!["INTEGER".into(), "BLOB".into(), "TEXT".into()],
            row_count: NativeTableRowCount::Exact(1),
            bounded_offset: false,
            applied_plan: None,
            cell_copy_kinds: vec![vec![
                Scalar,
                BinaryPreview(std::sync::Arc::<[u8]>::from([0u8, 128, 255])),
                Text,
            ]],
        });
        let mut rt = Runtime::new(
            state,
            crate::view,
            (960.0, 640.0),
            Env {
                system_dark: false,
                scale: 1.0,
            },
        );
        rt.poll = Some(crate::app_poll);
        rt.frame(0.0);
        let click = |rt: &mut Runtime<AppState>, key: &str| {
            let (x, y) = rt.find(key).expect("live requested element");
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(0.0);
        };
        click(&mut rt, "cell-0-1");
        let middle = |rt: &mut Runtime<AppState>, key: &str| {
            let (x, y) = rt.find(key).expect("live middle target");
            rt.button_down(x, y, rune::PointerButton::Middle);
            rt.frame(0.0);
            rt.button_up(x, y, rune::PointerButton::Middle);
            rt.settle_all();
            rt.frame(0.0);
        };
        middle(&mut rt, "cell-0-1");
        assert!(rt.find("table-cell-quick-look-binary-row-0").is_some());
        assert_eq!(rt.state.grid.focus(), (0, 1));
        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.settle_all();
        rt.frame(0.0);
        assert!(rt.find("table-cell-quick-look").is_none());
        click(&mut rt, "content-toolbar-detail-toggle");
        let key = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.key)
            .find(|k| k.starts_with("detail-owned-field-1-quick-look-"))
            .unwrap();
        for (key, expected) in [
            ("detail-owned-field-0-scalar", "1"),
            ("detail-owned-field-1-binary-size", "3 bytes"),
        ] {
            assert!(
                rt.elements().iter().any(|e| !e.exiting
                    && e.key.as_deref() == Some(key)
                    && e.text.as_deref() == Some(expected)),
                "{key} should display {expected}"
            );
        }
        middle(&mut rt, "detail-owned-field-1-binary-size");
        assert!(rt.find("table-detail-quick-look").is_some());
        assert!(rt.find("table-cell-quick-look").is_none());
        assert!(rt.elements().into_iter().any(|e| !e.exiting
            && e.key.as_deref() == Some("table-detail-quick-look-binary-row-0")
            && e.text.as_deref().is_some_and(|t| t.contains("00 80 ff"))));
        rt.state
            .grid
            .set_displayed_columns(Some(&["id".into(), "memo".into()]));
        rt.invalidate();
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.0);
        assert!(rt.find("table-detail-quick-look").is_none());
        assert!(rt.find(&key).is_none());
        assert!(!rt.elements().into_iter().any(|e| e.focused
            && e.key
                .as_deref()
                .is_some_and(|k| k == key || k.starts_with("table-detail-quick-look"))));
        assert_eq!(rt.state.grid.dirty_cells(), 0);
    }

    #[test]
    fn physical_middle_uses_off_selection_blob_and_json_without_moving_owner() {
        use datazen_ui_api::{
            NativeCellCopyKind::{BinaryPreview, Text, Unsupported},
            NativeTablePage, NativeTableRowCount,
        };
        use rune::{Env, PointerButton, Runtime};
        let mut state = customer_table();
        let json = r#" { "owned": ["R39_OWNED_MIDDLE_界"] } "#;
        state.grid.load_native_table_page(&NativeTablePage {
            page: TablePage {
                table: "customers".into(),
                columns: vec!["id".into(), "payload".into(), "memo".into()],
                rows: vec![
                    vec![
                        "1".into(),
                        "not a binary candidate".into(),
                        "other row".into(),
                    ],
                    vec![
                        "2".into(),
                        "lossy rendering must not be used".into(),
                        json.into(),
                    ],
                ],
                page: 0,
                page_size: 25,
                total_rows: 2,
                sort: None,
                filter: None,
                primary_key: vec!["id".into()],
                read_only: Some("fixture".into()),
            },
            column_types: vec!["INTEGER".into(), "BLOB".into(), "TEXT".into()],
            row_count: NativeTableRowCount::Exact(2),
            bounded_offset: false,
            applied_plan: None,
            cell_copy_kinds: vec![
                vec![Unsupported, Text, Text],
                vec![
                    Unsupported,
                    BinaryPreview(std::sync::Arc::<[u8]>::from([0u8, 128, 255])),
                    Text,
                ],
            ],
        });
        let mut rt = Runtime::new(
            state,
            crate::view,
            (960.0, 640.0),
            Env {
                system_dark: false,
                scale: 1.0,
            },
        );
        rt.poll = Some(crate::app_poll);
        rt.frame(0.0);
        let (x, y) = rt.find("cell-0-0").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.settle_all();
        rt.frame(0.0);
        let owner = rt.state.grid.detail_row_owner();
        assert_eq!(owner.map(|(row, _)| row), Some(0));
        let middle = |rt: &mut Runtime<AppState>, key: &str| {
            let (x, y) = rt.find(key).expect("live off-selection target");
            rt.button_down(x, y, PointerButton::Middle);
            rt.frame(0.0);
            rt.button_up(x, y, PointerButton::Middle);
            rt.settle_all();
            rt.frame(0.0);
        };
        middle(&mut rt, "cell-0-1");
        assert!(
            rt.find("table-cell-quick-look").is_none(),
            "declared BLOB display text proves no bytes"
        );
        middle(&mut rt, "cell-1-1");
        assert!(rt.elements().into_iter().any(|e| !e.exiting
            && e.key.as_deref() == Some("table-cell-quick-look-binary-row-0")
            && e.text.as_deref().is_some_and(|t| t.contains("00 80 ff"))));
        assert_eq!(rt.state.grid.focus(), (0, 0));
        assert_eq!(rt.state.grid.detail_row_owner(), owner);
        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.settle_all();
        rt.frame(0.0);
        assert!(rt.find("table-cell-quick-look").is_none());
        assert!(rt
            .elements()
            .into_iter()
            .any(|e| e.focused && e.focus_visible && e.key.as_deref() == Some("data-grid-scroll")));
        middle(&mut rt, "cell-1-2");
        assert!(rt.find("table-cell-quick-look-json-tree").is_some());
        assert_eq!(rt.state.grid.focus(), (0, 0));
        assert_eq!(rt.state.grid.detail_row_owner(), owner);
        rt.state
            .grid
            .set_displayed_columns(Some(&["id".into(), "payload".into()]));
        rt.invalidate();
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.0);
        assert!(
            rt.find("table-cell-quick-look").is_none(),
            "projection retirement closes the old modal"
        );
        assert!(rt.find("cell-1-2").is_none());
        assert_eq!(rt.state.grid.dirty_cells(), 0);
    }

    #[test]
    fn editable_quick_look_cancel_escape_and_save_only_touch_modal_or_local_draft() {
        use datazen_ui_api::{
            ColumnFilter, ColumnSort, DesktopAdapter,
            NativeCellCopyKind::{Text, Unsupported},
            NativeTablePage, NativeTableRowCount,
        };
        use rune::{Env, Key, KeyEvent, Mods, Runtime};

        struct DraftOnly;
        impl DesktopAdapter for DraftOnly {
            fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
                Ok(Vec::new())
            }
            fn read_table_page(
                &mut self,
                _: &str,
                _: u32,
                _: u32,
                _: Option<&ColumnSort>,
                _: Option<&ColumnFilter>,
            ) -> Result<TablePage, String> {
                panic!("Quick Look never rereads the table")
            }
            fn commit_cells(
                &mut self,
                _: &str,
                _: &[(u32, String, String)],
            ) -> Result<u32, String> {
                panic!("Quick Look cannot commit to the adapter")
            }
            fn begin_job(&mut self, _: datazen_ui_api::AdapterJob) -> bool {
                panic!("Quick Look save/cancel must not enqueue PreviewCells or CommitCells")
            }
            fn supports_native_cell_preview(&self) -> bool {
                true
            }
        }
        let raw = "source ".repeat(25);
        let mut state = customer_table();
        state.desktop = Box::new(DraftOnly);
        state.grid.load_native_table_page(&NativeTablePage {
            page: TablePage {
                table: "customers".into(),
                columns: vec!["id".into(), "memo".into()],
                rows: vec![
                    vec!["1".into(), raw.clone()],
                    vec!["2".into(), "second row ".repeat(25)],
                ],
                page: 0,
                page_size: 25,
                total_rows: 2,
                sort: None,
                filter: None,
                primary_key: vec!["id".into()],
                read_only: None,
            },
            column_types: vec!["INTEGER".into(), "TEXT".into()],
            row_count: NativeTableRowCount::Exact(2),
            bounded_offset: false,
            applied_plan: None,
            cell_copy_kinds: vec![vec![Unsupported, Text], vec![Unsupported, Text]],
        });
        let mut rt = Runtime::new(
            state,
            crate::view,
            (960.0, 640.0),
            Env {
                system_dark: false,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        let click = |rt: &mut Runtime<AppState>, key: &str| {
            let (x, y) = rt.find(key).expect("live requested element");
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(0.0);
        };
        click(&mut rt, "cell-0-1");
        click(&mut rt, "content-toolbar-detail-toggle");
        let opener = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.key)
            .find(|key| key.starts_with("detail-owned-field-1-quick-look-"))
            .unwrap();
        let edit_click = |rt: &mut Runtime<AppState>| {
            let input = rt
                .elements()
                .into_iter()
                .find(|e| {
                    e.key.as_deref() == Some("input")
                        && !e.exiting
                        && e.path.contains("/table-detail-quick-look-editor/")
                })
                .expect("actual TextArea input");
            let [x, y, w, h] = input.visible;
            rt.pointer_down(x + w / 2.0, y + h / 2.0);
            rt.pointer_up(x + w / 2.0, y + h / 2.0);
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(0.0);
            assert!(
                rt.elements().into_iter().any(|element| {
                    element.focused && element.path.contains("/table-detail-quick-look-editor/")
                }),
                "clicking the Quick Look editor must focus its text input"
            );
        };
        rt.state.grid.set_editable(false);
        rt.invalidate();
        rt.frame(0.0);
        click(&mut rt, &opener);
        assert!(rt.find("table-detail-quick-look-content").is_some());
        assert!(rt.find("table-detail-quick-look-editor").is_none());
        assert!(rt.find("table-detail-quick-look-save").is_none());
        click(&mut rt, "table-detail-quick-look-cancel");
        rt.state.grid.set_editable(true);
        rt.invalidate();
        rt.frame(0.0);
        let (x, y) = rt.find("cell-1-1").expect("unselected memo cell");
        rt.button_down(x, y, rune::PointerButton::Middle);
        rt.frame(0.0);
        rt.button_up(x, y, rune::PointerButton::Middle);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.0);
        assert!(rt.find("table-cell-quick-look-editor").is_some());
        assert!(rt.find("table-cell-quick-look-save").is_some());
        assert_eq!(rt.state.grid.focus(), (0, 1));
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.settle_all();
        rt.frame(0.0);
        assert!(rt.find("table-cell-quick-look").is_none());
        assert!(rt.state.grid.commit_batch().is_none());
        for via_escape in [false, true] {
            click(&mut rt, &opener);
            edit_click(&mut rt);
            rt.paste("draft-not-saved");
            rt.frame(0.0);
            assert!(rt.elements().into_iter().any(|e| !e.exiting
                && e.text
                    .as_deref()
                    .is_some_and(|text| text.contains("draft-not-saved"))));
            assert!(rt.state.grid.commit_batch().is_none());
            if via_escape {
                rt.key(KeyEvent {
                    key: Key::Escape,
                    mods: Mods::default(),
                });
                rt.settle_all();
                rt.frame(0.0);
            } else {
                click(&mut rt, "table-detail-quick-look-cancel");
            }
            assert!(rt.find("table-detail-quick-look").is_none());
            assert!(rt.state.grid.commit_batch().is_none());
            assert_eq!(rt.state.grid.original(0, 1), raw);
            assert!(rt.elements().into_iter().any(|e| !e.exiting
                && e.focused
                && e.key.as_deref() == Some(opener.as_str())
                && e.focus_visible == via_escape));
        }
        click(&mut rt, &opener);
        edit_click(&mut rt);
        rt.paste("only-local");
        rt.frame(0.0);
        click(&mut rt, "table-detail-quick-look-save");
        assert!(rt.find("table-detail-quick-look").is_none());
        assert_eq!(rt.state.grid.original(0, 1), raw);
        let batch = rt
            .state
            .grid
            .commit_batch()
            .expect("Save staged a normal Grid draft");
        assert_eq!(batch.rows[0].changes[0].0, "memo");
        assert_eq!(batch.rows[0].changes[0].1.as_deref(), Some(raw.as_str()));
        let staged = batch.rows[0].changes[0].2.as_deref().expect("staged text");
        assert!(staged.contains("only-local"));
        assert!(!staged.contains("draft-not-saved"));
        assert!(rt.elements().into_iter().any(|e| !e.exiting
            && e.key.as_deref() == Some("detail-owned-field-1-staged-text")
            && e.text.as_deref() == Some(staged)));
        assert!(
            rt.find(&opener).is_none(),
            "draft does not resurrect the loaded-value action"
        );
        assert_eq!(
            rt.state.grid.copy_source_cell(0, 1),
            None,
            "display-only draft cannot enter the attested copy path"
        );
        assert!(rt.elements().into_iter().any(|e| !e.exiting
            && e.focused
            && e.key.as_deref() == Some("content-toolbar-detail-toggle")));
    }

    #[test]
    fn mounted_cell_copy_uses_exact_typed_value_and_hides_unsupported_cells() {
        use rune::{Env, Runtime};
        let clipboard = rune::clipboard::memory();
        let mut rt = Runtime::new(
            customer_table_with_copy_data(true),
            crate::view,
            (1440.0, 900.0),
            Env {
                system_dark: false,
                scale: 1.0,
            },
        );
        rt.use_clipboard(&clipboard);
        rt.frame(0.0);
        let open = |rt: &mut Runtime<AppState>, key: &str| {
            let (x, y) = rt.find(key).expect("mounted cell");
            rt.secondary_down(x, y);
            rt.secondary_up(x, y);
            rt.settle_all();
            rt.frame(0.0);
        };
        for (cell, expected) in [
            ("cell-0-1", "  完整\tvalue\nend "),
            ("cell-0-2", ""),
            ("cell-1-1", ""),
        ] {
            open(&mut rt, cell);
            let (x, y) = rt.find("table-cell-context-item0").unwrap();
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.settle_all();
            rt.frame(0.0);
            assert_eq!(
                clipboard.text().as_deref().map(String::as_str),
                Some(expected)
            );
        }
        assert_eq!(
            rt.state.grid.focus(),
            (0, 1),
            "right-click did not move the selection"
        );
        open(&mut rt, "cell-1-2");
        assert!(
            rt.find("table-cell-context-menu").is_some(),
            "metadata action remains"
        );
        assert!(
            rt.find("table-cell-context-item1").is_none(),
            "unsupported binary is not copyable"
        );
        assert_eq!(clipboard.text().as_deref().map(String::as_str), Some(""));
        assert_eq!(rt.state.grid.dirty_cells(), 0);
    }
}
