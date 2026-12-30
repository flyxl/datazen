//! Port of `windows/connection/TableColumnFilter.tsx`.
//!
//! React is a column-visibility popover on the table toolbar: a toggle button
//! (with a `n/total` badge when filtered), a popover with select-all / clear-all
//! / reset, a search field filtering by name or data type, and a checkbox list
//! of columns with PK badges. Escape and an outside press close the popover,
//! and opening it focuses the search field. This port keeps that contract;
//! every change is emitted as a [`TableColumnFilterAction`] through an injected
//! host port — no fake IPC, clipboard or timer.
//!
//! ## Keys
//!
//! React `data-testid`s are kept verbatim: `table-column-filter-toggle`,
//! `column-filter-count-badge`, `table-column-filter-popover`,
//! `table-column-filter-select-all`, `table-column-filter-clear-all`,
//! `table-column-filter-reset`, `table-column-filter-search`,
//! `column-filter-item-{name}` and `column-filter-checkbox-{name}`.
//!
//! ## Local stand-ins (removal stage)
//!
//! The VM mirrors the props plus the two local `useState` values (`open`,
//! `searchQuery`); `loading` is a documented stand-in for a host-driven busy
//! state React does not render. The live host mounts the trigger in the grid
//! bar and anchors the shared body in the window overlay.

use crate::ui::bind_action as emit;
use crate::ui::typography;
use std::rc::Rc;

use rune::{col, icon, row, text, El, Key, KeyEvent, TextEdit, Tx};

use crate::i18n::t;
use crate::icons::{ICON_REFRESH, ICON_SEARCH, ICON_TABLE, ICON_X};
use crate::ui::field::TextField;
use crate::ui::kit::{kit, KitBorder};
use crate::ui::toggle::Checkbox;

pub const TOGGLE_KEY: &str = "table-column-filter-toggle";
pub const BADGE_KEY: &str = "column-filter-count-badge";
pub const POPOVER_KEY: &str = "table-column-filter-popover";
pub const SELECT_ALL_KEY: &str = "table-column-filter-select-all";
pub const CLEAR_ALL_KEY: &str = "table-column-filter-clear-all";
pub const RESET_KEY: &str = "table-column-filter-reset";
pub const SEARCH_KEY: &str = "table-column-filter-search";

/// React `ColumnSchema` fields the filter reads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FilterColumn {
    pub name: String,
    pub data_type: String,
    pub is_primary_key: bool,
}

/// Props plus the two local `useState` values.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableColumnFilterVm {
    pub columns: Vec<FilterColumn>,
    /// `null` means "all visible" (React's `visibleColumns`).
    pub visible_columns: Option<Vec<String>>,
    pub disabled: bool,
    pub open: bool,
    pub search_query: TextEdit,
    /// Stand-in: a host-driven busy state (React renders no such state).
    pub loading: bool,
}

/// Standalone controls use column names. The grid uses raw indices to
/// preserve column identity and resolves the current projection at click time.
pub(crate) fn toggle_visible<T: PartialEq>(
    mut current: Vec<T>,
    selected: T,
    total: usize,
) -> Option<Vec<T>> {
    let previous = current.len();
    current.retain(|item| item != &selected);
    if current.len() == previous {
        current.push(selected);
        if current.len() == total {
            return None;
        }
    }
    Some(current)
}

impl TableColumnFilterVm {
    pub fn all_column_names(&self) -> Vec<String> {
        self.columns
            .iter()
            .map(|column| column.name.clone())
            .collect()
    }

    /// React `activeVisible = visibleColumns ?? allColumnNames`.
    pub fn active_visible(&self) -> Vec<String> {
        self.visible_columns
            .clone()
            .unwrap_or_else(|| self.all_column_names())
    }

    /// React `visibleColumns !== null && visibleColumns.length < columns.length`.
    pub fn is_filtered(&self) -> bool {
        self.visible_columns
            .as_ref()
            .is_some_and(|visible| visible.len() < self.columns.len())
    }

    pub fn visible_count(&self) -> usize {
        self.visible_columns
            .as_ref()
            .map_or(self.columns.len(), Vec::len)
    }

    pub fn count_text(&self) -> String {
        format!("{}/{}", self.visible_count(), self.columns.len())
    }

    /// React `columns.filter(name/dataType includes the trimmed, lowered query)`.
    pub fn filtered_columns(&self) -> Vec<&FilterColumn> {
        let query = self.search_query.text.trim().to_lowercase();
        self.columns
            .iter()
            .filter(|column| {
                query.is_empty()
                    || column.name.to_lowercase().contains(&query)
                    || column.data_type.to_lowercase().contains(&query)
            })
            .collect()
    }

    /// React `handleToggleColumn`: remove a visible column; add a hidden one,
    /// collapsing to `None` (all) when the last hidden column is re-added.
    pub fn toggle_column(&self, name: &str) -> Option<Vec<String>> {
        toggle_visible(self.active_visible(), name.to_owned(), self.columns.len())
    }

    /// React's select-all / reset both pass `null`.
    pub fn select_all(&self) -> Option<Vec<String>> {
        None
    }

    /// React's clear-all passes `[]`.
    pub fn clear_all(&self) -> Option<Vec<String>> {
        Some(Vec::new())
    }
}

/// The interactions the filter emits. `Option<Vec<String>>` is the same
/// contract as React's `onChange`: `None` = all columns, empty = none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TableColumnFilterAction {
    ToggleOpen,
    ToggleColumn {
        name: String,
        next: Option<Vec<String>>,
    },
    SelectAll,
    ClearAll,
    Reset,
    SetSearch(String),
    Close,
}

pub type TableColumnFilterActionFn<S> = Rc<dyn Fn(&mut S, TableColumnFilterAction) + 'static>;
pub type SearchEditFn<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static>;

/// Build the filter into `layer`.
pub fn build<S: 'static>(
    vm: &TableColumnFilterVm,
    on_action: &Option<TableColumnFilterActionFn<S>>,
    search_edit: Option<SearchEditFn<S>>,
    dark: bool,
    layer: &mut Vec<El>,
) {
    let toggle_disabled = vm.disabled || vm.columns.is_empty();
    // React installs a document mousedown listener that closes the popover on
    // an outside press. A full-window transparent scrim behind the toggle and
    // popover carries that intent; the two controls stay above it and keep
    // their own presses. A disabled filter is inert, so it installs no scrim.
    if vm.open && !toggle_disabled {
        let scrim = row()
            .key("table-column-filter-dismiss")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .a11y_hidden();
        layer.push(scrim.on_press(emit(on_action, TableColumnFilterAction::Close)));
    }
    let mut toggle = trigger(vm, dark);
    if !toggle_disabled {
        toggle = toggle.on_press(emit(on_action, TableColumnFilterAction::ToggleOpen));
    }
    layer.push(toggle);

    if vm.open {
        let mut popover = popover(vm, on_action, search_edit, dark);
        // React's Escape handler closes the popover and returns focus to the
        // toggle; the popover carries the key handler when focused.
        let close = emit(on_action, TableColumnFilterAction::Close);
        popover =
            popover
                .focusable(true)
                .on_key(move |s: &mut S, event: &KeyEvent, _tx: &mut Tx| {
                    if event.key == Key::Escape {
                        close(s);
                        true
                    } else {
                        false
                    }
                });
        layer.push(popover);
    }
}

pub(crate) fn trigger(vm: &TableColumnFilterVm, dark: bool) -> El {
    let k = kit(dark);
    let toggle_disabled = vm.disabled || vm.columns.is_empty();
    let mut toggle = row()
        .key(TOGGLE_KEY)
        .role("button")
        .expanded(vm.open)
        .focusable(!toggle_disabled)
        .disabled(toggle_disabled)
        .h(24.0)
        .gap(4.0)
        .center_y()
        .px(6.0)
        .radius(crate::ui::BUTTON_RADIUS)
        .fill(if vm.is_filtered() {
            k.alpha(k.c.text_accent, 0.15)
        } else if vm.open {
            k.c.surface_raised
        } else {
            rune::Color::TRANSPARENT
        })
        .label(t("tableData.columnFilter"))
        .help(t("tableData.columnFilter"))
        .child(icon(&ICON_TABLE, 12.0).color(k.c.text_muted))
        .child(
            text(t("tableData.columnFilter"))
                .key("table-column-filter-label")
                .font(k.ty.text_small)
                .color(if vm.is_filtered() {
                    k.c.text_accent
                } else {
                    k.c.text_base
                }),
        );
    if vm.is_filtered() {
        toggle = toggle.child(typography::accent_caption(k, vm.count_text()).key(BADGE_KEY));
    }
    toggle
}

pub(crate) fn popover<S: 'static>(
    vm: &TableColumnFilterVm,
    on_action: &Option<TableColumnFilterActionFn<S>>,
    search_edit: Option<SearchEditFn<S>>,
    dark: bool,
) -> El {
    let k = kit(dark);
    use TableColumnFilterAction::{ClearAll, Reset, SelectAll};
    let action_button = |key: &'static str, message: &str, action| {
        let label = t(message);
        text(label.to_owned())
            .key(key)
            .role("button")
            .focusable(true)
            .label(label.to_owned())
            .font(k.ty.text_small)
            .color(k.c.text_accent)
            .on_press(emit(on_action, action))
    };
    let header = crate::ui::layout::flexible_row("table-column-filter-header")
        .center_y()
        .justify_between()
        .pb(8.0)
        .child(
            row()
                .gap(4.0)
                .center_y()
                .child(typography::body(k, t("tableData.visibleColumns")))
                .child(typography::caption(k, vm.count_text())),
        )
        .child(
            row()
                .gap(4.0)
                .center_y()
                .child(action_button(
                    SELECT_ALL_KEY,
                    "tableData.selectAllColumns",
                    SelectAll,
                ))
                .child(action_button(
                    CLEAR_ALL_KEY,
                    "tableData.deselectAllColumns",
                    ClearAll,
                ))
                .child({
                    if vm.is_filtered() {
                        action_button(RESET_KEY, "tableData.resetColumns", Reset)
                            .child(icon(&ICON_REFRESH, 10.0).color(k.c.text_muted))
                    } else {
                        row()
                            .key("table-column-filter-reset-absent")
                            .size(0.0, 0.0)
                            .a11y_hidden()
                    }
                }),
        );

    let mut field = TextField::new(SEARCH_KEY, &vm.search_query)
        .grow()
        .pad_x(8.0)
        .text_style(k.ty.text_small)
        .placeholder(t("tableData.searchColumns"));
    if let Some(edit) = search_edit {
        field = field.on_edit(rune::edit_access(move |s: &mut S| edit(s)));
    } else {
        field = field.disabled(true);
    }
    let search = crate::ui::layout::flexible_aligned_row("table-column-filter-search-row", 4.0)
        .mt(8.0)
        .child(icon(&ICON_SEARCH, 14.0).color(k.c.text_muted))
        .child(field.build(dark))
        .child({
            if !vm.search_query.text.is_empty() {
                icon(&ICON_X, 12.0)
                    .key("table-column-filter-search-clear")
                    .role("button")
                    .label(t("common.close"))
                    .on_press(emit(
                        on_action,
                        TableColumnFilterAction::SetSearch(String::new()),
                    ))
            } else {
                row()
                    .key("table-column-filter-search-clear-absent")
                    .size(0.0, 0.0)
                    .a11y_hidden()
            }
        });

    let mut list = crate::ui::layout::flexible_column("table-column-filter-list")
        .mt(8.0)
        .gap(2.0);
    let filtered = vm.filtered_columns();
    if filtered.is_empty() {
        list = list.child(
            crate::ui::layout::full_row("table-column-filter-no-columns")
                .py(16.0)
                .child(typography::secondary(k, t("tableData.noColumnsFound"))),
        );
    }
    // Share one snapshot instead of prebuilding two full projections per row.
    let active = Rc::new(vm.active_visible());
    let visible: std::collections::HashSet<_> = active.iter().collect();
    let total = vm.columns.len();
    for column in filtered {
        let checked = visible.contains(&column.name);
        let toggle = on_action.as_ref().map(|callback| {
            let name = column.name.clone();
            let active = Rc::clone(&active);
            let callback = Rc::clone(callback);
            move |state: &mut S| {
                let next = toggle_visible((*active).clone(), name.clone(), total);
                callback(
                    state,
                    TableColumnFilterAction::ToggleColumn {
                        name: name.clone(),
                        next,
                    },
                );
            }
        });
        let mut check = Checkbox::new(format!("column-filter-checkbox-{}", column.name), checked)
            .label(column.name.clone());
        if let Some(action) = toggle.clone() {
            check = check.on_toggle(action);
        }
        let mut item = crate::ui::layout::flexible_aligned_row(
            format!("column-filter-item-{}", column.name),
            8.0,
        )
        .px(8.0)
        .py(6.0)
        .radius(4.0)
        .hover(k.c.surface_raised)
        .child(check.build(k))
        .child(
            text(column.name.clone())
                .key(format!("column-filter-name-{}", column.name))
                .font(k.ty.text_small)
                .color(if checked {
                    k.c.text_base
                } else {
                    k.c.text_muted
                })
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        );
        if column.is_primary_key {
            item = item.child(
                typography::accent_caption(k, "PK")
                    .key(format!("column-filter-pk-{}", column.name)),
            );
        }
        item = item.child(
            typography::muted_code(k, column.data_type.clone())
                .key(format!("column-filter-type-{}", column.name)),
        );
        if let Some(action) = toggle {
            item = item.on_press(action);
        }
        list = list.child(item);
    }

    col()
        .key(POPOVER_KEY)
        .role("dialog")
        .w(288.0)
        .min_h(0.0)
        .padding(10.0)
        .framed(k, 12.0, k.c.surface_base)
        .child(header)
        .child(search)
        .child(list.max_h(240.0).scroll(rune::ScrollSpec {
            stick_bottom: false,
        }))
}
