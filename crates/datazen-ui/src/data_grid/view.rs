use crate::ui::kit::KitBorder;
use crate::ui::layout;
use crate::ui::layout::Flexible;
use crate::ui::typography::styled_text;
use std::borrow::Cow;

use datazen_ui_api::{
    row_height_for_density,
    types::{DEFAULT_GRID_AUTO_HIDE_SCROLLBAR, DEFAULT_GRID_DENSITY, DEFAULT_GRID_ROW_NUMBERS},
    NativeTableRowCount,
};
use rune::{col, el, row, text, El, GrowthSpec, LiveRegion, ScrollPos, TextStyle};

use crate::i18n::t;
use crate::icons::{ICON_ARROW_DOWN_WIDE_NARROW, ICON_ARROW_UP_DOWN, ICON_ARROW_UP_NARROW_WIDE};
use crate::ui::palette;

use super::{field_filter, freeze, DataGrid, GUTTER_W, ROW_H};
use crate::ui::field::TextField;
use crate::ui::scrollbars;
mod cells;
mod feedback;
mod filters;
mod paging;
mod sheet;

use feedback::{fk_parts, pending_changes_bar, status_banner};
use filters::filter_bar;
use paging::{fits_empty_page_label, footer, table_data_pager};
use sheet::sheet;

// Chromium TableHeader uses h-10 (40px) for the two-line metadata header.
// Only a typed Table Data page opts into it; row density is independent.
const TYPED_TABLE_HEADER_H: f32 = 40.0;
const TABLE_HEADER_PAD: f32 = 8.0;
const TABLE_SORT_GAP: f32 = 4.0;
const TABLE_SORT_SLOT: f32 = 20.0;
const TABLE_SORT_GLYPH: f32 = 14.0;
const TABLE_SORT_MIN_LABEL: f32 = 36.0;

/// Which grid a render call targets: the table page's or the query result's.
/// The result keys are prefixed so both can be mounted in one frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridSlot {
    Table,
    Result,
    /// The sync wizard's preview: the same look and keys as a result page; the
    /// tools page and the workspace never mount at once.
    SyncPreview,
}

impl GridSlot {
    fn key(self, base: &str) -> String {
        match self {
            Self::Table => base.to_owned(),
            Self::Result | Self::SyncPreview => format!("result-{base}"),
        }
    }
}

pub fn grid_of<'a>(state: &'a crate::AppState, slot: GridSlot) -> &'a DataGrid {
    match slot {
        GridSlot::Table => &state.grid,
        GridSlot::Result => state
            .result_grid
            .as_ref()
            .expect("the result grid is mounted"),
        GridSlot::SyncPreview => state
            .sync_preview_grid
            .as_ref()
            .expect("the sync preview grid is mounted"),
    }
}

#[derive(Clone, Copy)]
struct CellPaint {
    query_result: bool,
    catalog_view: bool,
    dark: bool,
    alternating_rows: bool,
    show_row_numbers: bool,
    auto_hide_scrollbars: bool,
    last_column_extra: f32,
    row_height: f32,
    file_number_ink: Option<rune::Color>,
    file_sort_indicators: bool,
    table_pinned: Option<u32>,
    table_header_lease: Option<freeze::HeaderLease>,
    column_header_lease: Option<freeze::HeaderLease>,
    column_resize_lease: Option<freeze::HeaderLease>,
    table_close_lease: Option<super::close_tab::Lease>,
    table_viewport_width: Option<f32>,
    time_display_current: bool,
}

impl CellPaint {
    fn for_slot(state: &crate::AppState, slot: GridSlot, dark: bool) -> Self {
        // Settings applies to the two user-facing data grids, not Sync's
        // independent comparison preview.
        let shared = slot != GridSlot::SyncPreview;
        let row_height = match slot {
            GridSlot::SyncPreview => ROW_H,
            GridSlot::Table | GridSlot::Result => {
                let base = if slot == GridSlot::Result {
                    32
                } else {
                    ROW_H as i64
                };
                let density = state
                    .desktop
                    .read_native_grid_density()
                    .unwrap_or(DEFAULT_GRID_DENSITY);
                row_height_for_density(base, density) as f32
            }
        };
        // The host's currently opened profile, not a name from a row or
        // the fallback demo connection. Other drivers have their own type hints.
        let file_table = slot == GridSlot::Table && state.has_file_table_profile();
        Self {
            dark,
            query_result: slot == GridSlot::Result,
            catalog_view: slot == GridSlot::Table && state.selected_bound_view(),
            file_number_ink: file_table.then(|| palette::file_table_number_ink(dark)),
            file_sort_indicators: file_table && state.can_cycle_table_sort(),
            table_pinned: if file_table {
                freeze::frozen_columns(state)
            } else {
                (slot == GridSlot::Result).then_some(0)
            },
            table_header_lease: if file_table {
                freeze::header_lease(state)
            } else {
                None
            },
            column_header_lease: if slot == GridSlot::Table {
                freeze::column_header_lease(state)
            } else {
                None
            },
            column_resize_lease: if slot == GridSlot::Table {
                freeze::table_data_resize_lease(state)
            } else {
                None
            },
            table_close_lease: if slot == GridSlot::Table {
                super::close_tab::current(state)
            } else {
                None
            },
            table_viewport_width: None,
            time_display_current: slot == GridSlot::Table && state.time_display_paint_is_current(),
            alternating_rows: !shared
                || state
                    .desktop
                    .read_native_grid_alternating_rows()
                    .unwrap_or(true),
            show_row_numbers: !shared
                || state
                    .desktop
                    .read_native_grid_row_numbers()
                    .unwrap_or(DEFAULT_GRID_ROW_NUMBERS),
            auto_hide_scrollbars: shared
                && state
                    .desktop
                    .read_native_grid_auto_hide_scrollbar()
                    .unwrap_or(DEFAULT_GRID_AUTO_HIDE_SCROLLBAR),
            last_column_extra: 0.0,
            row_height,
        }
    }

    fn gutter_width(self) -> f32 {
        if self.show_row_numbers {
            GUTTER_W
        } else {
            0.0
        }
    }

    fn column_width(self, grid: &DataGrid, display: u32, raw: u32) -> f32 {
        let width = grid.col_w(raw);
        if display + 1 == grid.displayed_count() {
            width + self.last_column_extra
        } else {
            width
        }
    }

    fn columns(self, grid: &DataGrid) -> Vec<u32> {
        match self.table_pinned {
            Some(pinned) => grid.built_columns_with_pin(pinned, self.table_viewport_width),
            None => grid.built_columns(),
        }
    }

    fn is_pinned(self, col: u32) -> bool {
        col < self
            .table_pinned
            .unwrap_or(if self.catalog_view { 0 } else { 1 })
    }

    fn pin(self, item: El, grid: &DataGrid, col: u32) -> El {
        if !self.is_pinned(col) {
            return item;
        }
        let item = item.sticky_left(self.gutter_width() + grid.x_of_col(col));
        if self.table_pinned == Some(col + 1) {
            // Original Table Data marks the last pinned column. Paint only:
            // this seam does not alter widths, content offsets or hit boxes.
            let k = crate::ui::kit::kit(self.dark);
            item.border_sides([0.0, 2.0, 0.0, 0.0], k.alpha(k.c.border_focus, 0.4))
        } else {
            item
        }
    }

    fn pin_gutter(self, gutter: El) -> El {
        if self.table_pinned.is_some_and(|count| count > 0) {
            gutter.sticky_left(0.0)
        } else {
            gutter
        }
    }

    fn row_background(self, row_index: u32, gp: palette::GridPalette) -> rune::Color {
        if self.query_result || self.catalog_view {
            let colors = &crate::ui::kit::kit(self.dark).c;
            if self.alternating_rows && row_index % 2 == 1 {
                colors.surface_base.mix(colors.surface_raised, 0.5)
            } else {
                colors.surface_base
            }
        } else if !self.alternating_rows || row_index % 2 == 0 {
            gp.zebra_even
        } else if self.dark {
            gp.zebra_odd_dark
        } else {
            gp.zebra_odd_light
        }
    }
}

const EMPTY_QUERY_RESULT_HEIGHT: f32 = 112.0;
const STANDARD_QUERY_ROW_HEIGHT: f32 = 32.0;
const RESULT_FRAME_MARGIN: f32 = 4.0;
const RESULT_FRAME_BORDER: f32 = 1.0;
const RESULT_COLUMN_BORDER_OPACITY: f32 = 0.3;

/// Height estimate for the outer sheet before the whole Query pane is capped.
/// React estimates regular rows at the standard density even when the user's
/// actual grid density changes; a single real row must still be usable.
pub(crate) fn query_result_auto_grid_height(
    state: &crate::AppState,
    grid: &DataGrid,
    dark: bool,
    frame_width: f32,
) -> f32 {
    let paint = CellPaint::for_slot(state, GridSlot::Result, dark);
    let body = if grid.rows == 0 {
        EMPTY_QUERY_RESULT_HEIGHT
    } else {
        (grid.rows as f32 * STANDARD_QUERY_ROW_HEIGHT).max(paint.row_height)
    };
    let grid_width = frame_width - 2.0 * RESULT_FRAME_BORDER;
    let strip = if grid.sheet_data_width() + paint.gutter_width() > grid_width {
        scrollbars::STRIP
    } else {
        0.0
    };
    grid_header_height(grid, GridSlot::Result) + body + strip + RESULT_FRAME_BORDER
}

fn grid_column_type(grid: &DataGrid, slot: GridSlot, column: u32) -> Option<&str> {
    match slot {
        GridSlot::Table => grid.column_type(column),
        // Computed columns can carry a NULL type placeholder even for
        // non-null values. Keep the original metadata for export and edits.
        GridSlot::Result => grid
            .query_column_type(column)
            .filter(|ty| !ty.trim().eq_ignore_ascii_case("NULL")),
        GridSlot::SyncPreview => None,
    }
}

fn grid_header_height(grid: &DataGrid, slot: GridSlot) -> f32 {
    if slot == GridSlot::Result {
        41.0
    } else if (0..grid.cols).any(|column| grid_column_type(grid, slot, column).is_some()) {
        TYPED_TABLE_HEADER_H
    } else {
        ROW_H
    }
}

/// Identity of an exact empty first-page viewport, not of a placeholder.
pub(super) fn empty_table_close_focus_key(state: &crate::AppState) -> Option<String> {
    let grid = &state.grid;
    if !fits_empty_page_label(grid.row_count(), grid.rows, grid.page())
        || state.filter.is_some()
        || !state.structured_filter.is_empty()
        || grid.is_projected()
    {
        return None;
    }
    super::close_tab::current(state)?;
    let (tab, session, read) = state.table_page_size_control_owner()?;
    Some(format!(
        "data-grid-empty-close-focus-{tab}-{session}-{read}"
    ))
}

pub fn panel(
    state: &crate::AppState,
    ink: rune::Color,
    muted: rune::Color,
    well: rune::Color,
    viewport: rune::Color,
    dark: bool,
    live_file: bool,
    live_table: bool,
    field_filter_trigger: Option<El>,
    layer: &mut Vec<El>,
) -> El {
    let grid = &state.grid;
    let catalog_view = state.selected_bound_view();
    let panel = layout::pane("data-grid").gap(if catalog_view {
        0.0
    } else if live_file {
        0.0
    } else {
        8.0
    });
    let status =
        || styled_text(status_line(grid, live_table), label_style(), muted).key("data-grid-status");
    let active_selection = grid.has_selection();
    let delete_row = crate::native_row_deletion::button(state, ink);
    let export = super::native_export::trigger(
        state,
        dark,
        "table-data-export",
        crate::components::data_table::data_export_dialog_options::ExportScope::CurrentPage,
        None,
    );
    let (selection_toolbar_controls, selection_fk_details, field_filter_trigger) = if live_file
        && !catalog_view
        && (state.selected_bound_table().is_none()
            || !state.fk_breadcrumbs.is_empty()
            || state.outbound_fk_of_focus().is_some())
    {
        let (controls, details) =
            fk_parts(state, ink, muted, well, live_file, field_filter_trigger);
        (controls, details, None)
    } else {
        (None, None, field_filter_trigger)
    };
    let (status_top, status_in_pager, fk_field_filter) = if catalog_view {
        (
            Some(super::view_grid_controls::selection(
                state,
                dark,
                field_filter_trigger,
                export,
                delete_row,
            )),
            None,
            None,
        )
    } else if live_file {
        // Match React's selection strip: row selection, field filtering and
        // export share one line below the live-table transaction controls.
        let controls = Some(
            layout::flexible_row("table-grid-selection-bar")
                .h(34.0)
                .px(8.0)
                .center_y()
                .gap(8.0)
                .child(super::view_grid_controls::select_all_checkbox(state, dark))
                .children(super::view_grid_controls::selection_summary(state, dark))
                .child(if active_selection && !grid.is_row_selection() {
                    status().flex_width().truncate()
                } else {
                    row().grow(1.0)
                })
                .children(delete_row)
                .children(selection_toolbar_controls)
                .children(export),
        );
        (
            controls,
            (!active_selection).then(|| status().min_w(0.0).truncate()),
            field_filter_trigger,
        )
    } else {
        let status = if field_filter_trigger.is_some() || export.is_some() || delete_row.is_some() {
            let mut row = layout::flexible_row("table-grid-selection-bar").center_y();
            let mut status = status().flex_width();
            if super::detail::is_open(state) || export.is_some() {
                row = row.gap(8.0);
                status = status.truncate();
            }
            row.child(super::view_grid_controls::select_all_checkbox(state, dark))
                .children(super::view_grid_controls::selection_summary(state, dark))
                .child(status)
                .children(delete_row)
                .children(field_filter_trigger)
                .children(export)
        } else {
            status()
        };
        (Some(status), None, None)
    };
    let empty_focus_key = empty_table_close_focus_key(state);
    let data = if grid.is_projected() && grid.displayed_count() == 0 {
        field_filter::empty(state, dark)
    } else {
        sheet(
            grid,
            GridSlot::Table,
            ink,
            viewport,
            None,
            CellPaint::for_slot(state, GridSlot::Table, dark),
            empty_focus_key.as_deref(),
        )
    };
    // The empty viewport has no cell that can supply keyboard focus. Add
    // a real Tab stop around the existing sheet without inventing a row or
    // taking pointer/keyboard events from its header or neighboring controls.
    let data = if let Some(key) = empty_focus_key {
        col()
            .key(key)
            .role("region")
            .label(t("dataTable.empty"))
            .w_full()
            .flex_height()
            .focusable(true)
            .focus_ring(2.0, 0.0, crate::ui::theme::accent(dark))
            .child(data)
    } else {
        data
    };
    let pager = if live_file {
        table_data_pager(state, ink, muted, dark, status_in_pager, live_table, layer)
    } else {
        footer(state, ink, muted, dark, live_table, layer)
    };
    let banners = status_banner(state, muted, well, live_file, dark);
    let changes = if live_table {
        crate::native_table_transactions::pending_changes(state, dark)
    } else {
        pending_changes_bar(state, muted, well)
    };
    let commit_status = crate::native_table_transactions::commit_status(state, dark);
    let tx_controls = crate::native_table_transactions::transaction_controls(state, dark);
    let (toolbar_controls, fk_details) = if live_file && !catalog_view {
        (None, selection_fk_details)
    } else if state.selected_bound_table().is_none()
        || !state.fk_breadcrumbs.is_empty()
        || state.outbound_fk_of_focus().is_some()
    {
        fk_parts(state, ink, muted, well, live_file, fk_field_filter)
    } else {
        (None, None)
    };
    let filter = filter_bar(
        state,
        ink,
        muted,
        well,
        dark,
        live_file,
        toolbar_controls,
        layer,
    );
    if live_file {
        let panel = panel
            .child(filter)
            .children(banners)
            .children(commit_status)
            .children(tx_controls)
            .children(changes)
            .children(fk_details);
        let k = crate::ui::kit::kit(dark);
        let surface = layout::pane("table-data-surface")
            .outlined(k, 6.0)
            .border_layout()
            .fill(viewport);
        let (panel, surface) = if catalog_view {
            (panel, surface.clip_rounded(6.0).children(status_top))
        } else {
            (panel.children(status_top), surface)
        };
        panel.child(
            surface.child(data).child(
                col()
                    .w_full()
                    .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_base)
                    .border_layout()
                    .child(pager),
            ),
        )
    } else {
        panel
            .children(status_top)
            .children(banners)
            .children(commit_status)
            .children(tx_controls)
            .children(changes)
            .child(filter)
            .children(fk_details)
            .child(data)
            .child(pager)
    }
}

/// The query result area: the same sheet as the table page, without the filter
/// bar and the footer, and not editable. The sync preview reuses it.
pub fn result_panel(
    state: &crate::AppState,
    grid: &DataGrid,
    slot: GridSlot,
    ink: rune::Color,
    muted: rune::Color,
    well: rune::Color,
    dark: bool,
) -> El {
    result_panel_with_height(state, grid, slot, ink, muted, well, dark, Some(200.0))
}

/// The live Query split owns the Result table's available height, whether
/// estimated from its content or pinned. Sync Preview stays fixed.
pub(crate) fn flexible_query_result_panel(
    state: &crate::AppState,
    grid: &DataGrid,
    ink: rune::Color,
    muted: rune::Color,
    well: rune::Color,
    dark: bool,
) -> El {
    result_panel_with_height(state, grid, GridSlot::Result, ink, muted, well, dark, None)
}

pub(crate) fn query_result_viewport_floor(state: &crate::AppState, dark: bool) -> f32 {
    // Sticky header, one full density-adjusted row and room for a real
    // horizontal gutter if the columns overflow.
    let header = state
        .result_grid
        .as_ref()
        .map_or(ROW_H, |grid| grid_header_height(grid, GridSlot::Result));
    header
        + CellPaint::for_slot(state, GridSlot::Result, dark)
            .row_height
            .max(STANDARD_QUERY_ROW_HEIGHT)
        + scrollbars::STRIP
        + RESULT_FRAME_BORDER
}

fn result_panel_with_height(
    state: &crate::AppState,
    grid: &DataGrid,
    slot: GridSlot,
    ink: rune::Color,
    muted: rune::Color,
    well: rune::Color,
    dark: bool,
    fixed_height: Option<f32>,
) -> El {
    let panel = layout::stack("result-grid", 8.0);
    let panel = if fixed_height.is_none() {
        panel
            .grow(1.0)
            .min_h(query_result_viewport_floor(state, dark))
    } else {
        panel
    };
    let sheet = sheet(
        grid,
        slot,
        ink,
        well,
        fixed_height,
        CellPaint::for_slot(state, slot, dark),
        None,
    );
    if slot == GridSlot::Result {
        let kit = crate::ui::kit::kit(dark);
        let border = RESULT_FRAME_BORDER;
        let corners = [0.0, 0.0, kit.radius.md, kit.radius.md];
        let frame = col().w_full().pr(RESULT_FRAME_MARGIN);
        let frame = if fixed_height.is_none() {
            frame
                .grow(1.0)
                .min_h(query_result_viewport_floor(state, dark))
        } else {
            frame
        };
        frame.child(
            panel
                .px(border)
                .pb(border)
                .corners(corners)
                .clip_corners(corners)
                .border_sides([0.0, border, border, border], kit.c.border_base)
                .child(sheet),
        )
    } else {
        panel
            .child(
                styled_text(
                    format!(
                        "{} · {} rows × {} cols",
                        grid.table_label(),
                        grid.rows,
                        grid.cols
                    ),
                    label_style(),
                    muted,
                )
                .key("result-grid-status"),
            )
            .child(sheet)
    }
}

/// Native tables already show staged counts in the transaction bar.
pub(super) fn status_line(grid: &DataGrid, has_transaction_bar: bool) -> String {
    let mut parts = vec![t("hub.gridShape")
        .replace("{rows}", &grid.rows.to_string())
        .replace("{columns}", &grid.displayed_count().to_string())];
    if grid.is_row_selection() {
        parts.push(t("hub.selectedRows").replace("{n}", &grid.selected_row_count().to_string()));
    } else if grid.has_selection() {
        let (r0, r1, c0, c1) = grid.rect();
        let first = grid.displayed_index(c0).unwrap_or(c0);
        let last = grid.displayed_index(c1).unwrap_or(c1);
        let count = (u64::from(r1 - r0) + 1) * (u64::from(last.abs_diff(first)) + 1);
        if count == 1 {
            let row = grid
                .page()
                .saturating_mul(grid.page_size())
                .saturating_add(r0 + 1);
            parts.push(format!("R{row}C{}", first + 1));
        } else {
            parts.push(t("hub.selectedCells").replace("{n}", &count.to_string()));
        }
    }
    if grid.is_editing() {
        parts.push(t("hub.editingCell").to_owned());
    } else if !has_transaction_bar && (grid.has_selection() || grid.dirty_cells() > 0) {
        parts.push(t("hub.dirtyCells").replace("{n}", &grid.dirty_cells().to_string()));
    }
    parts.join(" · ")
}

pub(super) fn table_count_text(grid: &DataGrid) -> String {
    match grid.row_count() {
        NativeTableRowCount::Exact(total) => format!("{total} rows"),
        NativeTableRowCount::Estimated(total) => format!(
            "{} {}",
            t("pagination.rowCountEstimated").replace("{count}", &total.to_string()),
            t("connWin.rowCount"),
        ),
        NativeTableRowCount::Unknown => t("pagination.rowsUnknown").to_owned(),
    }
}

pub(super) fn table_page_text(grid: &DataGrid) -> String {
    let current = u64::from(grid.page()) + 1;
    match grid.exact_page_count() {
        Some(pages) => t("hub.pages")
            .replace("{n}", &current.to_string())
            .replace("{total}", &pages.to_string()),
        None => t("hub.page").replace("{n}", &current.to_string()),
    }
}

pub(super) fn label_style() -> TextStyle {
    TextStyle::new(12.0, 400.0)
}
