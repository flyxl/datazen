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

use super::{field_filter, freeze, scrollbars, DataGrid, GUTTER_W, ROW_H};
use crate::ui::field::TextField;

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
    sqlite_number_ink: Option<rune::Color>,
    sqlite_sort_indicators: bool,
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
        let sqlite_table = slot == GridSlot::Table
            && state
                .desktop_connection
                .as_ref()
                .zip(state.desktop_connections.as_ref())
                .is_some_and(|(id, profiles)| {
                    profiles
                        .iter()
                        .any(|profile| &profile.id == id && profile.engine == "sqlite")
                });
        Self {
            dark,
            query_result: slot == GridSlot::Result,
            catalog_view: slot == GridSlot::Table && state.selected_bound_view(),
            sqlite_number_ink: sqlite_table.then(|| palette::sqlite_table_number_ink(dark)),
            sqlite_sort_indicators: sqlite_table && state.can_cycle_table_sort(),
            table_pinned: if sqlite_table {
                freeze::frozen_columns(state)
            } else {
                (slot == GridSlot::Result).then_some(0)
            },
            table_header_lease: if sqlite_table {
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

fn empty_table_status(dark: bool, height: f32) -> El {
    let k = crate::ui::kit::kit(dark);
    col()
        .key("data-grid-empty-status")
        .role("status")
        .live_region(LiveRegion::Polite)
        .w_full()
        .h(height)
        .items_center()
        .justify_center()
        .gap(4.0)
        .px(16.0)
        .child(
            text(t("dataTable.empty"))
                .key("data-grid-empty-text")
                .font(k.ty.small)
                .color(k.c.text_muted),
        )
        .child(
            text(t("dataTable.emptyHint"))
                .key("data-grid-empty-hint")
                .font(k.ty.small)
                .color(k.alpha(k.c.text_muted, 0.8)),
        )
}

/// The scrolling sheet the table page and the query result share: a sticky header
/// over a window of virtual rows.
fn sheet(
    grid: &DataGrid,
    slot: GridSlot,
    ink: rune::Color,
    well: rune::Color,
    fixed_height: Option<f32>,
    mut paint: CellPaint,
    empty_table_focus: Option<&str>,
) -> El {
    let scroll_x = grid.scroll_x();
    let table_scroll =
        (slot == GridSlot::Table).then(|| (grid.table_scroll_y(), grid.table_viewport_width()));
    let scroll_key = slot.key("data-grid-scroll");
    let data_width = grid.sheet_data_width();
    let header_h = if paint.catalog_view {
        41.0
    } else {
        grid_header_height(grid, slot)
    };
    let classic = slot != GridSlot::SyncPreview;
    // Measure the unpadded area, not the viewport inset by the bar itself.
    // Table Data follows the actual layout; fixed result grids keep their
    // existing height and only invalidate when the measured width changes.
    let frame = classic
        .then(|| {
            rune::memo::layout_with(&scrollbars::area_key(&scroll_key), move |rect| {
                [rect[2], fixed_height.unwrap_or(rect[3])]
            })
        })
        .flatten();
    let query_empty = slot == GridSlot::Result && grid.rows == 0;
    let table_empty = slot == GridSlot::Table && grid.has_page() && grid.rows == 0;
    let body_h = if query_empty {
        EMPTY_QUERY_RESULT_HEIGHT
    } else if table_empty {
        frame.map_or(EMPTY_QUERY_RESULT_HEIGHT, |[_, height]| {
            (height - header_h).max(EMPTY_QUERY_RESULT_HEIGHT + paint.row_height)
        })
    } else {
        grid.rows as f32 * paint.row_height
    };
    let gutters = scrollbars::Gutters::for_content(
        frame,
        [paint.gutter_width() + data_width, header_h + body_h],
    );
    paint.table_viewport_width = frame.map(|[width, _]| (width - gutters.right()).max(0.0));
    // Stretch only the last displayed column. Keep the stored widths and
    // overflow calculation independent of the current window size.
    let natural_width = paint.gutter_width() + data_width;
    if grid.displayed_count() > 0 {
        paint.last_column_extra =
            (paint.table_viewport_width.unwrap_or_default() - natural_width).max(0.0);
    }
    let width = natural_width + paint.last_column_extra;
    let width = if query_empty || table_empty {
        width.max(frame.map_or(0.0, |[w, _]| w - gutters.right()))
    } else {
        width
    };
    // Changing the estimated height alone keeps old measured heights in Rune's
    // ledger. Key the virtual stack by its geometry, not the data it paints:
    // row/cell keys, the viewport, and keyed reveals keep their identities.
    let rows_key = if paint.row_height == ROW_H {
        slot.key("data-grid-rows")
    } else {
        slot.key(&format!("data-grid-rows-{}", paint.row_height as i64))
    };
    // Use only a measured no-overflow frame. This puts the hit target in
    // normal flow directly below the sticky header and never in a scroll track.
    // Keep its edges inside the frame to avoid pixel rounding creating overflow.
    let empty_hit = empty_table_focus.zip(frame).and_then(|(key, [w, h])| {
        (w.is_finite() && h.is_finite() && width <= w && w > 1.0 && h > header_h + 1.0)
            .then(|| (key.to_owned(), w - 1.0, h - header_h - 1.0))
    });
    let sheet_width = empty_hit.as_ref().map_or(width, |(_, w, _)| width.max(*w));
    let header = header_row(grid, slot, ink, paint, header_h);
    let header = if empty_hit.is_some() {
        header.w(width)
    } else {
        header
    };
    let sheet = col()
        .key(slot.key("data-grid-sheet"))
        .w(sheet_width)
        .child(header.sticky_top(0.0));
    let sheet = if query_empty {
        let filtered = grid.result_row_filter().is_some();
        let k = crate::ui::kit::kit(paint.dark);
        sheet.child(
            row()
                .key(if filtered {
                    "result-find-no-matches"
                } else {
                    "result-grid-empty"
                })
                .w_full()
                .h(EMPTY_QUERY_RESULT_HEIGHT)
                .justify_center()
                .center_y()
                .role("status")
                .child(
                    text(t(if filtered {
                        "resultFind.noRows"
                    } else {
                        "sqlFile.noResults"
                    }))
                    .font(k.ty.text_small)
                    .color(k.c.text_muted),
                ),
        )
    } else if let Some((focus_key, w, h)) = empty_hit {
        // Keep the empty body as a click target so its focusable parent can
        // offer the same close-tab shortcut as the React grid, while exposing
        // the shared empty-state message to sighted and assistive users.
        sheet.child(
            el().key("data-grid-empty-body-hit")
                .size(w, h)
                .child(
                    empty_table_status(paint.dark, EMPTY_QUERY_RESULT_HEIGHT).mt(paint.row_height),
                )
                .on_press_tx(move |state: &mut crate::AppState, tx| {
                    if tx.button() == rune::PointerButton::Primary
                        && empty_table_close_focus_key(state).as_deref() == Some(focus_key.as_str())
                    {
                        tx.focus(focus_key.as_str(), false);
                    }
                }),
        )
    } else if table_empty {
        sheet.child(empty_table_status(paint.dark, EMPTY_QUERY_RESULT_HEIGHT).mt(paint.row_height))
    } else {
        sheet.child(
            col()
                .key(rows_key)
                .w(width)
                .growth(GrowthSpec::default())
                .virtual_rows(
                    grid.rows as usize,
                    paint.row_height,
                    move |_state: &crate::AppState, index| {
                        Cow::Owned(slot.key(&format!("grid-row-{index}")))
                    },
                    move |state: &crate::AppState, index| {
                        paint_row(state, grid_of(state, slot), slot, index as u32, ink, paint)
                    },
                )
                .virtual_rows_version(1u32),
        )
    };
    let (focus_row, focus_col) = grid.focus();
    let active = grid
        .row_selection_focus()
        .or_else(|| grid.selected_row())
        .map_or_else(
            || format!("cell-{focus_row}-{focus_col}"),
            |row| {
                if paint.show_row_numbers {
                    format!("rownum-{row}")
                } else {
                    format!("grid-row-{row}")
                }
            },
        );
    let viewport = col().key(scroll_key).w_full();
    let viewport = if slot == GridSlot::Result {
        // A cell click can move actual Rune focus here, without adding a
        // Tab stop or changing focus/selection in table or Sync Preview grids.
        viewport.focusable(true).tab_index(-1)
    } else {
        viewport
    };
    let viewport = if slot == GridSlot::Table && paint.table_close_lease.is_some() {
        viewport.focusable(true).tab_index(-1)
    } else {
        viewport
    };
    let viewport = if let Some(lease) = paint
        .column_header_lease
        .filter(|_| slot == GridSlot::Table)
    {
        viewport
            .focusable(true)
            .tab_index(-1)
            .on_key(move |state: &mut crate::AppState, ev, tx| {
                super::detail::owns_grid_space(state, lease, ev, tx)
                    && crate::app_key(state, ev, tx)
            })
    } else {
        viewport
    };
    let viewport = match fixed_height {
        Some(height) => viewport.h(height),
        None => viewport.grow(1.0).min_h(0.0),
    };
    let viewport = if !grid.is_projected() || grid.has_selection() {
        viewport.active_descendant(slot.key(&active))
    } else {
        viewport
    };
    let viewport = viewport
        .fill(well)
        .radius(if slot == GridSlot::Result { 0.0 } else { 8.0 })
        .role("grid")
        .label(grid.table_label())
        .a11y_value(format!(
            "{} rows × {} columns",
            grid.rows,
            grid.displayed_count()
        ))
        .scroll_xy()
        .on_scroll_offset(move |at: ScrollPos| {
            scroll_x.set(at.offset[0]);
            if let Some((scroll_y, width)) = &table_scroll {
                scroll_y.set(at.offset[1]);
                width.set(at.viewport[0]);
            }
        })
        .child(sheet);
    if classic {
        let k = crate::ui::kit::kit(paint.dark);
        scrollbars::attach::<crate::AppState>(
            viewport,
            gutters,
            well,
            k.c.border_strong,
            k.c.text_faint,
            paint.auto_hide_scrollbars,
        )
    } else {
        viewport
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
    live_sqlite: bool,
    live_table: bool,
    field_filter_trigger: Option<El>,
    layer: &mut Vec<El>,
) -> El {
    let grid = &state.grid;
    let catalog_view = state.selected_bound_view();
    let panel = col()
        .key("data-grid")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(if catalog_view {
            0.0
        } else if live_sqlite {
            0.0
        } else {
            8.0
        });
    let status = || {
        text(status_line(grid, live_table))
            .font(label_style())
            .color(muted)
            .key("data-grid-status")
    };
    let active_selection = grid.has_selection();
    let delete_row = crate::native_row_deletion::button(state, ink);
    let export = super::native_export::trigger(
        state,
        dark,
        "table-data-export",
        crate::components::data_table::data_export_dialog_options::ExportScope::CurrentPage,
        None,
    );
    let (selection_toolbar_controls, selection_fk_details, field_filter_trigger) = if live_sqlite
        && !catalog_view
        && (state.selected_bound_table().is_none()
            || !state.fk_breadcrumbs.is_empty()
            || state.outbound_fk_of_focus().is_some())
    {
        let (controls, details) =
            fk_parts(state, ink, muted, well, live_sqlite, field_filter_trigger);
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
    } else if live_sqlite {
        // Match React's selection strip: row selection, field filtering and
        // export share one line below the live-table transaction controls.
        let controls = Some(
            row()
                .key("table-grid-selection-bar")
                .w_full()
                .min_w(0.0)
                .h(34.0)
                .px(8.0)
                .center_y()
                .gap(8.0)
                .child(super::view_grid_controls::select_all_checkbox(state, dark))
                .children(super::view_grid_controls::selection_summary(state, dark))
                .child(if active_selection && !grid.is_row_selection() {
                    status().grow(1.0).min_w(0.0).truncate()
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
            let mut row = row()
                .key("table-grid-selection-bar")
                .w_full()
                .min_w(0.0)
                .center_y();
            let mut status = status().grow(1.0).min_w(0.0);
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
            .grow(1.0)
            .min_h(0.0)
            .focusable(true)
            .focus_ring(2.0, 0.0, crate::ui::theme::accent(dark))
            .child(data)
    } else {
        data
    };
    let pager = if live_sqlite {
        table_data_pager(state, ink, muted, dark, status_in_pager, live_table, layer)
    } else {
        footer(state, ink, muted, dark, live_table, layer)
    };
    let banners = status_banner(state, muted, well, live_sqlite, dark);
    let changes = if live_table {
        crate::native_table_transactions::pending_changes(state, dark)
    } else {
        pending_changes_bar(state, muted, well)
    };
    let commit_status = crate::native_table_transactions::commit_status(state, dark);
    let tx_controls = crate::native_table_transactions::transaction_controls(state, dark);
    let (toolbar_controls, fk_details) = if live_sqlite && !catalog_view {
        (None, selection_fk_details)
    } else if state.selected_bound_table().is_none()
        || !state.fk_breadcrumbs.is_empty()
        || state.outbound_fk_of_focus().is_some()
    {
        fk_parts(state, ink, muted, well, live_sqlite, fk_field_filter)
    } else {
        (None, None)
    };
    let filter = filter_bar(
        state,
        ink,
        muted,
        well,
        dark,
        live_sqlite,
        toolbar_controls,
        layer,
    );
    if live_sqlite {
        let panel = panel
            .child(filter)
            .children(banners)
            .children(commit_status)
            .children(tx_controls)
            .children(changes)
            .children(fk_details);
        let k = crate::ui::kit::kit(dark);
        let surface = col()
            .key("table-data-surface")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .radius(6.0)
            .border(1.0, k.c.border_base)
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

/// A4: status banner (状态横幅) surfacing load/save/read-only/filter and errors.
fn status_banner(
    state: &crate::AppState,
    muted: rune::Color,
    well: rune::Color,
    compact: bool,
    dark: bool,
) -> Option<El> {
    let grid = &state.grid;
    let mut lines: Vec<(String, String)> = Vec::new();
    if state.table_loading.is_some() {
        lines.push(("table-loading-banner".into(), "Loading table page…".into()));
    }
    if let Some(error) = super::binary_load::current_error(state) {
        lines.push(("table-binary-load-error".into(), error.to_owned()));
    }
    if let Some(error) = state.active_cell_preview_error() {
        lines.push(("pending-preview-error".into(), error.to_owned()));
    }
    if state.commit_loading.is_some() {
        lines.push((
            "commit-loading-banner".into(),
            "Saving staged changes…".into(),
        ));
    }
    if let Some(reason) = grid
        .read_only_reason()
        .filter(|_| !state.selected_bound_view())
    {
        lines.push((
            "grid-readonly".into(),
            t("query.gridReadOnly.tooltip").replace("{reason}", reason),
        ));
    }
    if let Some(filter) = &state.filter {
        lines.push((
            "grid-filter-active".into(),
            format!("Filter: {} contains \"{}\"", filter.column, filter.contains),
        ));
    }
    if let Some(error) = &state.fk_error {
        // "fk-error" kept for existing tests/consumers.
        lines.push(("fk-error".into(), error.clone()));
    }
    let view = state.selected_bound_view() && grid.has_page();
    if compact && lines.is_empty() && !view {
        return None;
    }
    let mut col_el = col()
        .key("grid-status-banner")
        .w_full()
        .gap(if compact { 2.0 } else { 4.0 });
    for (key, msg) in lines {
        let mut label = text(msg.clone()).font(label_style()).color(muted);
        let mut notice = row()
            .key(key)
            .w_full()
            .h(24.0)
            .px(8.0)
            .center_y()
            .radius(6.0)
            .fill(well);
        if compact {
            label = label.min_w(0.0).truncate();
            notice = notice.description(msg);
        }
        col_el = col_el.child(notice.child(label));
    }
    Some(col_el.children(super::view_grid_controls::status(state, dark)))
}

/// A4: pending/staged changes bar (待提交条) showing staged change count.
/// Commit/Rollback buttons remain in the footer for stable hit-testing and
/// compatibility with existing interactions.
fn pending_changes_bar(
    state: &crate::AppState,
    muted: rune::Color,
    well: rune::Color,
) -> Option<El> {
    let dirty = state.grid.dirty_cells();
    if dirty == 0 || state.grid.read_only_reason().is_some() {
        // A zero-height child would still consume a panel gap.
        return None;
    }
    let mut bar = row()
        .key("pending-changes-bar")
        .w_full()
        .h(28.0)
        .px(8.0)
        .gap(8.0)
        .center_y()
        .radius(6.0)
        .fill(well)
        .child(
            text(format!(
                "{dirty} pending change{} — use Commit/Rollback",
                if dirty == 1 { "" } else { "s" }
            ))
            .font(label_style())
            .color(muted),
        );
    if state.desktop.supports_native_cell_preview() && state.commit_loading.is_none() {
        let preview = row()
            .key("pending-preview")
            .h(24.0)
            .px(8.0)
            .center_y()
            .role("button")
            .radius(crate::ui::BUTTON_RADIUS)
            .focusable(true)
            .label(t("tableData.preview"))
            .child(
                text(t("tableData.preview"))
                    .font(label_style())
                    .color(muted),
            )
            .on_press_tx(crate::AppState::request_cell_preview);
        bar = bar.child(crate::ui::dialog::focused_enter(
            preview,
            "pending-preview".into(),
            crate::AppState::request_cell_preview,
        ));
        if state.cell_preview_loading() {
            bar = bar.child(
                text(t("common.loading"))
                    .key("pending-preview-loading")
                    .role("status")
                    .font(label_style())
                    .color(muted),
            );
        }
    }
    Some(bar)
}

/// T5: foreign-key navigation bar with A4 breadcrumb trail.
fn fk_parts(
    state: &crate::AppState,
    ink: rune::Color,
    muted: rune::Color,
    well: rune::Color,
    compact: bool,
    field_filter: Option<El>,
) -> (Option<El>, Option<El>) {
    let mut bar = row().key("fk-navigation").h(28.0).center_y();
    bar = if compact {
        bar.gap(4.0)
    } else {
        bar.w_full().gap(8.0)
    };
    if let Some((key, index)) = state.outbound_fk_of_focus() {
        let target = key
            .target_columns
            .get(index)
            .cloned()
            .unwrap_or_else(|| "?".into());
        let mut jump = row()
            .key("fk-go-to")
            .h(24.0)
            .px(8.0)
            .center_y()
            .radius(crate::ui::BUTTON_RADIUS)
            .fill(well)
            .on_press(|state: &mut crate::AppState| state.go_to_referenced_row());
        let mut caption = text(format!("\u{2192} {} · {}", key.target_table, target))
            .font(label_style())
            .color(ink);
        if compact {
            let target_label = format!("{} · {}", key.target_table, target);
            jump = jump
                .max_w(108.0)
                .role("button")
                .focusable(true)
                .label(target_label.clone())
                .help(target_label);
            caption = caption.min_w(0.0).truncate();
            jump = crate::ui::dialog::focused_enter(
                jump,
                "fk-go-to".into(),
                |state: &mut crate::AppState, _| {
                    state.go_to_referenced_row();
                },
            );
        }
        bar = bar.child(jump.child(caption));
    }
    let inbound_open = state.inbound_refs.is_some();
    let reference_label = if inbound_open {
        t("hub.closeInbound")
    } else {
        t("hub.inbound")
    };
    let see_references = move |state: &mut crate::AppState| {
        if inbound_open {
            state.close_inbound_refs();
        } else {
            state.load_inbound_refs();
        }
    };
    if state.selected_bound_table().is_none() {
        let references = row()
            .key("fk-referenced-by")
            .h(24.0)
            .px(8.0)
            .center_y()
            .radius(crate::ui::BUTTON_RADIUS)
            .fill(well)
            .child(text(reference_label).font(label_style()).color(ink))
            .on_press(see_references);
        bar = bar.child(if compact {
            crate::ui::dialog::focused_enter(
                references
                    .role("button")
                    .label(reference_label)
                    .focusable(true),
                "fk-referenced-by".into(),
                move |state, _| see_references(state),
            )
        } else {
            references
        });
    }
    bar = bar.children(field_filter);
    let loading = state.inbound_loading.is_some();
    let loading_notice = || {
        text("scanning the references…")
            .key("fk-inbound-loading")
            .font(label_style())
            .color(muted)
    };
    if loading && !compact {
        bar = bar.child(loading_notice());
    }
    let details_open =
        !state.fk_breadcrumbs.is_empty() || state.inbound_refs.is_some() || (compact && loading);
    let mut column = col().key("fk-bar").w_full().gap(4.0);
    // Legacy keeps its existing wrapper, ordering and geometry.
    let toolbar = if compact {
        Some(bar)
    } else {
        column = column.child(bar);
        None
    };
    if compact && loading {
        column = column.child(loading_notice());
    }
    // A4: breadcrumb trail of FK navigation steps.
    if !state.fk_breadcrumbs.is_empty() {
        let mut crumbs = row()
            .key("fk-breadcrumbs")
            .w_full()
            .h(24.0)
            .gap(4.0)
            .center_y();
        for (i, crumb) in state.fk_breadcrumbs.iter().enumerate() {
            crumbs = crumbs.child(
                row()
                    .key(format!("fk-crumb-{i}"))
                    .h(22.0)
                    .px(8.0)
                    .center_y()
                    .radius(6.0)
                    .fill(well)
                    .child(
                        text(format!("{} ›", crumb.label))
                            .font(label_style())
                            .color(ink),
                    )
                    .on_press(move |state: &mut crate::AppState| {
                        state.navigate_fk_breadcrumb(i);
                    }),
            );
        }
        crumbs = crumbs.child(
            text(state.grid.table_label().to_owned())
                .key("fk-crumb-current")
                .font(label_style())
                .color(muted),
        );
        column = column.child(crumbs);
    }
    if let Some(refs) = &state.inbound_refs {
        let mut list = col().key("fk-inbound-list").w_full().gap(4.0);
        if refs.is_empty() {
            list = list.child(
                text("No table references this one".to_owned())
                    .key("fk-inbound-empty")
                    .font(label_style())
                    .color(muted),
            );
        }
        for (index, reference) in refs.iter().enumerate() {
            list = list.child(
                row()
                    .key(format!("fk-inbound-{index}"))
                    .w_full()
                    .h(24.0)
                    .px(8.0)
                    .center_y()
                    .radius(6.0)
                    .fill(well)
                    .child(
                        text(format!(
                            "\u{2190} {} · {} (references {})",
                            reference.table, reference.column, reference.referenced_column
                        ))
                        .font(label_style())
                        .color(ink),
                    )
                    .on_press(move |state: &mut crate::AppState| {
                        state.locate_inbound_ref(index);
                    }),
            );
        }
        column = column.child(list);
    }
    (toolbar, (!compact || details_open).then_some(column))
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
    let panel = col().key("result-grid").w_full().gap(8.0);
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
                text(format!(
                    "{} · {} rows × {} cols",
                    grid.table_label(),
                    grid.rows,
                    grid.cols
                ))
                .font(label_style())
                .color(muted)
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

fn can_refresh_table_data(state: &crate::AppState, owner: (u32, u32)) -> bool {
    super::filter_sql::panel_owner(state) == Some(owner)
        && state.table_loading.is_none()
        && state.connect_loading.is_none()
        && state.commit_loading.is_none()
        && !state.grid.is_editing()
        && state.grid.dirty_cells() == 0
}

fn table_data_refresh(state: &crate::AppState, owner: (u32, u32), dark: bool) -> El {
    let k = crate::ui::kit::kit(dark);
    let enabled = can_refresh_table_data(state, owner);
    let button = row()
        .key("table-data-refresh")
        .w(28.0)
        .min_w(28.0)
        .h(28.0)
        .center()
        .radius(crate::ui::BUTTON_RADIUS)
        .role("button")
        .label(t("connWin.refresh"))
        .disabled(!enabled)
        .hover(k.c.surface_raised)
        .child(
            rune::icon(&crate::icons::ICON_REFRESH, 14.0).color(if enabled {
                k.c.text_muted
            } else {
                k.c.border_base
            }),
        );
    if !enabled {
        return button;
    }
    let refresh = move |state: &mut crate::AppState, _: &mut rune::Tx| {
        if can_refresh_table_data(state, owner) {
            state.reload_table_page();
        }
    };
    crate::ui::dialog::focused_enter(
        button.focusable(true).on_press_tx(refresh),
        "table-data-refresh".to_owned(),
        refresh,
    )
}

/// One text filter on one column: a column chip that cycles, a text field, the row count.
fn filter_bar(
    state: &crate::AppState,
    ink: rune::Color,
    muted: rune::Color,
    well: rune::Color,
    dark: bool,
    live_sqlite: bool,
    toolbar_controls: Option<El>,
    layer: &mut Vec<El>,
) -> El {
    let column = state.grid.column_name(state.filter_column).unwrap_or("-");
    let label = text(format!("in: {column}")).font(label_style()).color(ink);
    let chip = row()
        .key("filter-column")
        .h(24.0)
        .px(8.0)
        .center_y()
        .radius(crate::ui::BUTTON_RADIUS)
        .fill(well)
        .on_press(|state: &mut crate::AppState| state.cycle_filter_column());
    let field = TextField::new("filter-input", &state.filter_editor)
        .text_style(label_style())
        .on_edit(|state: &mut crate::AppState| &mut state.filter_editor)
        .on_submit(|state: &mut crate::AppState, tx| {
            state.apply_filter();
            tx.blur();
        });
    let count = text(table_count_text(&state.grid))
        .key("grid-filter-count")
        .font(label_style())
        .color(muted);
    let mut bar = row()
        .key("grid-filter")
        .w_full()
        .gap(if state.selected_bound_view() {
            2.0
        } else {
            8.0
        })
        .center_y();
    if let Some(filter) = state.selected_bound_value_filter() {
        let label = format!("{} · {}", t("valueSearch.title"), filter.value);
        bar = bar.child(
            row()
                .key("value-search-clear-locate")
                .role("button")
                .label(t("common.clear"))
                .help(label.clone())
                .focusable(true)
                .h(24.0)
                .px(8.0)
                .max_w(220.0)
                .center_y()
                .radius(crate::ui::BUTTON_RADIUS)
                .fill(well)
                .child(text(label).font(label_style()).truncate())
                .on_press(|state: &mut crate::AppState| state.clear_bound_value_filter()),
        );
    }
    if live_sqlite {
        let k = crate::ui::kit::kit(dark);
        let contains = t("filter.contains");
        let owner = super::filter_sql::panel_owner(state);
        let open = super::filter_sql::panel_open(state);
        let vm = crate::views::table_filter_toolbar::TableFilterToolbarVm {
            loading: state.table_loading.is_some(),
            filter_panel_open: open,
            applied_filter_count: super::filter_sql::applied(state).len(),
            draft_filter_count: usize::from(!state.filter_editor.text.trim().is_empty()),
            ..Default::default()
        };
        if let Some(owner) = owner {
            bar = bar.child(table_data_refresh(state, owner, dark)).child(
                crate::views::table_filter_toolbar::manual_toggle(
                    &vm,
                    dark,
                    move |s: &mut crate::AppState| super::filter_sql::set_panel(s, owner, !open),
                ),
            );
        }
        if let Some((epoch, candidate)) = state.table_time_display_control() {
            let label = match state.builtin_language() {
                datazen_ui_api::BuiltinLanguage::English => "Refresh for Time Display",
                datazen_ui_api::BuiltinLanguage::SimplifiedChinese => "刷新时间显示",
            };
            let request = move |s: &mut crate::AppState, _: &mut rune::Tx| {
                s.request_table_time_display(epoch, &candidate);
            };
            let button = crate::ui::dialog::focused_enter(
                row()
                    .key("table-time-display-refresh")
                    .role("button")
                    .focusable(true)
                    .label(label)
                    .h(28.0)
                    .px(8.0)
                    .center_y()
                    .radius(crate::ui::BUTTON_RADIUS)
                    .focus_ring(2.0, 1.0, k.c.border_focus)
                    .hover(k.c.surface_raised)
                    .child(text(label).font(label_style()).color(ink))
                    .on_press_tx(request.clone()),
                "table-time-display-refresh".to_owned(),
                request,
            );
            bar = bar.child(button);
        }
        if state.table_time_display_failed() {
            let label = match state.builtin_language() {
                datazen_ui_api::BuiltinLanguage::English => {
                    "Time Display could not refresh. Previous rows were kept."
                }
                datazen_ui_api::BuiltinLanguage::SimplifiedChinese => {
                    "无法刷新时间显示。已保留原有数据行。"
                }
            };
            bar = bar.child(
                text(label)
                    .key("table-time-display-failed")
                    .role("status")
                    .font(label_style())
                    .color(muted)
                    .wrap(),
            );
        }
        // Real trailing controls use the same lane. With an unusually narrow
        // details pane they wrap together instead of obscuring the filter.
        let view_owner = owner.filter(|_| state.selected_bound_view());
        let (controls, composer) = super::table_toolbar::controls(state, dark, layer);
        bar = bar.children(controls);
        // Keep the view's filter lane to one row, with the setup label
        // truncating before the shortcut field loses its usable width.
        let bar = if view_owner.is_some() && state.selected_bound_value_filter().is_none() {
            bar.items_start()
        } else {
            bar.flex_wrap()
        };
        let bar = bar
            .min_h(33.0)
            .px(8.0)
            .py(2.0)
            .fill(k.c.layer_01)
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
            .border_layout();
        let quick = if let Some(owner) = owner {
            row()
                .min_w(84.0)
                .grow(1.0)
                .pl(4.0)
                .child(super::quick_filter::field(state, owner, dark))
        } else {
            row()
                .min_w(212.0)
                .grow(1.0)
                .gap(6.0)
                .center_y()
                .child(
                    chip.max_w(86.0)
                        .label(format!("in: {column}"))
                        .child(label.truncate()),
                )
                .child(count.max_w(44.0).truncate())
                .child(
                    field
                        .height(28.0)
                        .grow()
                        .pad_x(8.0)
                        .radius(4.0)
                        .fill(k.c.layer_01)
                        .border(1.0, k.c.border_base)
                        .placeholder(contains)
                        .label(format!("{column}: {contains}"))
                        .build(dark),
                )
        };
        let bar = bar.child(quick);
        let bar = super::filter_layout::append_secondary_controls(
            bar,
            toolbar_controls,
            k.c.layer_01,
            k.c.border_base,
        );
        let Some(owner) = owner else {
            return bar;
        };
        use crate::components::{
            filter::{FilterCondition, FilterConditionChip, FilterConnector, FilterValue},
            filter_editor::{FilterColumn, FilterEditor, FilterPanelMode},
        };
        let columns: Vec<_> = (0..state.grid.cols)
            .filter_map(|index| {
                state.grid.column_name(index).map(|name| FilterColumn {
                    name: name.into(),
                    column_type: state.grid.column_type(index).map(str::to_owned),
                })
            })
            .collect();
        let applied_plan = super::filter_sql::applied(state);
        let draft_plan = super::filter_sql::draft(state);
        let chip = |f: &datazen_ui_api::FilterCondition| {
            let value = f
                .value
                .as_ref()
                .map(|v| {
                    FilterValue::Single(
                        v.as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| v.to_string()),
                    )
                })
                .unwrap_or(FilterValue::None);
            FilterCondition::new(f.column.as_str(), f.operator.as_str(), value).connector(
                f.connector.map(|c| match c {
                    datazen_ui_api::FilterConnector::And => FilterConnector::And,
                    datazen_ui_api::FilterConnector::Or => FilterConnector::Or,
                }),
            )
        };
        let applied = applied_plan.iter().map(chip).collect::<Vec<_>>();
        let draft = draft_plan
            .as_ref()
            .map(|f| f.iter().map(chip).collect::<Vec<_>>())
            .unwrap_or_default();
        let column = state
            .grid
            .column_name(state.grid.filter_panel_column)
            .unwrap_or("-");
        let connection = |c| match c {
            datazen_ui_api::FilterConnector::And => FilterConnector::And,
            datazen_ui_api::FilterConnector::Or => FilterConnector::Or,
        };
        let any_scope = super::filter_sql::any_column_expansion(state, "");
        let editor = FilterEditor::<crate::AppState>::new(
            &columns,
            &applied,
            connection(state.structured_logic),
            &draft,
            connection(state.grid.filter_draft_logic),
            open,
        )
        .loading(vm.loading)
        .mode(state.grid.filter_mode)
        .any_column(
            any_scope.searchable_columns.len(),
            any_scope.skipped_columns.len(),
        )
        .host_state(&state.grid.filter_editor_host)
        .host_mut(|s| &mut s.grid.filter_editor_host)
        .raw_preview_only()
        .raw_where_supported(!state.selected_bound_view())
        .on_apply_raw_where(move |s, value| {
            super::filter_sql::preview_raw(
                s,
                owner,
                value,
                super::filter_sql::PreviewOpener::RawButton,
            )
        })
        .on_submit_raw_preview(move |s, value| {
            super::filter_sql::preview_raw(
                s,
                owner,
                value,
                super::filter_sql::PreviewOpener::RawInput,
            )
        })
        .on_mode_change(move |s, mode| super::filter_sql::set_mode(s, owner, mode))
        .on_apply_any_column(move |s, value| super::filter_sql::apply_any_column(s, owner, &value))
        .on_open_change(move |s, open| super::filter_sql::set_panel(s, owner, open))
        .on_add(move |s, _| super::filter_sql::set_panel(s, owner, true))
        .on_clear(move |s| {
            if super::filter_sql::panel_owner(s) == Some(owner) {
                s.grid.filter_panel_value = rune::TextEdit::new(String::new());
                s.grid.filter_extra.clear();
                s.grid.filter_first_present = false;
                s.grid.filter_editing = None;
                s.grid.filter_panel_operator = 0;
                s.grid.filter_picker = None;
                s.filter_editor = rune::TextEdit::new(String::new());
                s.apply_filter();
            }
        });
        let mut panel = col().key("native-table-filter").w_full().min_w(0.0);
        if open && state.grid.filter_mode == FilterPanelMode::Structured {
            use rune_kit::{Button, ButtonVariant, ControlSize};
            let hide = Button::new(t("filter.collapse"))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut crate::AppState| {
                    super::filter_sql::set_panel(s, owner, false)
                })
                .build(k)
                .key("filter-collapse");
            let apply = Button::new(t("filter.apply"))
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Small)
                .disabled(
                    vm.loading
                        || draft_plan.as_ref().is_err()
                        || (draft_plan.as_ref().ok() == Some(&applied_plan)
                            && state.grid.filter_draft_logic == state.structured_logic),
                )
                .on_press(move |s: &mut crate::AppState| {
                    super::filter_sql::apply_panel(s, owner);
                })
                .build(k)
                .key("filter-apply");
            use super::filter_sql::{picker, Picker};
            let column_button = picker(state, owner, Picker::Column(None), layer, k);
            let field = TextField::new("filter-condition-value", &state.grid.filter_panel_value)
                .on_edit(|s: &mut crate::AppState| &mut s.grid.filter_panel_value)
                .on_submit(move |s: &mut crate::AppState, tx| {
                    super::filter_sql::finish_row_edit(s, owner, 0, tx)
                })
                .height(28.0)
                .grow()
                .pad_x(8.0)
                .radius(4.0)
                .border(1.0, k.c.border_base)
                .label(format!(
                    "{column}: {}",
                    super::filter_sql::operator_label(state.grid.filter_panel_operator)
                ))
                .build(dark);
            let operator = picker(state, owner, Picker::Operator(None), layer, k);
            let add = Button::new(t("filter.add"))
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Small)
                .disabled(vm.loading)
                .on_press(move |s: &mut crate::AppState| super::filter_sql::add_row(s, owner))
                .build(k)
                .key("filter-add");
            let condition_chip = |index: usize, condition: datazen_ui_api::FilterCondition| {
                let field = if index == 0 {
                    "filter-condition-value".to_owned()
                } else {
                    format!("filter-condition-value-{}", index - 1)
                };
                let needs_input = condition.value.is_some();
                FilterConditionChip::new(format!("filter-chip-{index}"), chip(&condition))
                    .disabled(vm.loading)
                    .on_edit_tx(move |s: &mut crate::AppState, tx| {
                        if super::filter_sql::panel_owner(s) == Some(owner)
                            && super::filter_sql::panel_open(s)
                            && s.table_loading.is_none()
                        {
                            s.grid.filter_editing = Some(index);
                            let target = if needs_input {
                                field.clone()
                            } else if index == 0 {
                                "filter-condition-operator-trigger".to_owned()
                            } else {
                                format!("filter-condition-operator-{}-trigger", index - 1)
                            };
                            tx.focus(target, tx.by_keys());
                        }
                    })
                    .on_remove(move |s: &mut crate::AppState| {
                        super::filter_sql::remove_row(s, owner, index)
                    })
                    .build(dark)
            };
            let mut body = col().gap(6.0);
            if state.grid.filter_first_present {
                if let Some(rule) = super::filter_sql::draft_row(state, 0)
                    .ok()
                    .flatten()
                    .filter(|_| state.grid.filter_editing != Some(0))
                {
                    body = body.child(condition_chip(0, rule));
                } else {
                    let mut controls = row()
                        .gap(6.0)
                        .items_center()
                        .min_w(0.0)
                        .child(column_button)
                        .child(operator);
                    if super::filter_sql::needs_value(state.grid.filter_panel_operator) {
                        controls = controls.child(field);
                    }
                    let remove = Button::new(t("common.remove"))
                        .variant(ButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .disabled(vm.loading)
                        .on_press(move |s: &mut crate::AppState| {
                            super::filter_sql::remove_row(s, owner, 0)
                        })
                        .build(k)
                        .key("filter-condition-remove-first");
                    body = body.child(controls.child(remove));
                }
            } else {
                body = body.child(
                    text(t("filter.noActive"))
                        .key("filter-no-active")
                        .font(label_style())
                        .color(muted),
                );
            }
            if draft_plan.is_err() {
                body = body.child(
                    text(t("filter.incomplete"))
                        .key("filter-structured-error")
                        .font(label_style())
                        .color(muted),
                );
            }
            for (i, extra) in state.grid.filter_extra.iter().enumerate() {
                let label = state.grid.column_name(extra.column).unwrap_or("-");
                let mut connector = row()
                    .key(format!("filter-condition-connector-{i}"))
                    .gap(2.0);
                if extra.connector.is_none() {
                    connector = connector
                        .layer_opacity(0.7)
                        .description(t("filter.connectorInherited"));
                }
                for option in [
                    datazen_ui_api::FilterConnector::And,
                    datazen_ui_api::FilterConnector::Or,
                ] {
                    let update = move |s: &mut crate::AppState| {
                        if super::filter_sql::panel_owner(s) == Some(owner)
                            && super::filter_sql::panel_open(s)
                            && s.table_loading.is_none()
                        {
                            if let Some(row) = s.grid.filter_extra.get_mut(i) {
                                row.connector = Some(option);
                            }
                        }
                    };
                    let key = format!("filter-condition-{}-{i}", option.as_str());
                    let button = Button::new(option.as_str().to_ascii_uppercase())
                        .variant(
                            if extra.connector.unwrap_or(state.grid.filter_draft_logic) == option {
                                ButtonVariant::Contrast
                            } else {
                                ButtonVariant::Ghost
                            },
                        )
                        .control_size(ControlSize::Small)
                        .disabled(vm.loading)
                        .on_press(update)
                        .build(k)
                        .key(key.as_str())
                        .checked(
                            extra.connector.unwrap_or(state.grid.filter_draft_logic) == option,
                        );
                    connector = connector.child(crate::ui::dialog::focused_enter(
                        button,
                        key,
                        move |s, _| update(s),
                    ));
                }
                if let Some(rule) = super::filter_sql::draft_row(state, i + 1)
                    .ok()
                    .flatten()
                    .filter(|_| state.grid.filter_editing != Some(i + 1))
                {
                    body = body.child(
                        row()
                            .gap(6.0)
                            .items_center()
                            .min_w(0.0)
                            .child(connector)
                            .child(condition_chip(i + 1, rule)),
                    );
                    continue;
                }
                let column = picker(state, owner, Picker::Column(Some(i)), layer, k);
                let operator = picker(state, owner, Picker::Operator(Some(i)), layer, k);
                let value = TextField::new(&format!("filter-condition-value-{i}"), &extra.value)
                    .on_edit(move |s: &mut crate::AppState| {
                        s.grid
                            .filter_extra
                            .get_mut(i)
                            .map(|r| &mut r.value)
                            .unwrap_or(&mut s.grid.filter_panel_value)
                    })
                    .on_submit(move |s: &mut crate::AppState, tx| {
                        super::filter_sql::finish_row_edit(s, owner, i + 1, tx)
                    })
                    .height(28.0)
                    .grow()
                    .border(1.0, k.c.border_base)
                    .label(label)
                    .build(dark);
                let remove = Button::new(t("common.remove"))
                    .variant(ButtonVariant::Ghost)
                    .control_size(ControlSize::Small)
                    .disabled(vm.loading)
                    .on_press(move |s: &mut crate::AppState| {
                        super::filter_sql::remove_row(s, owner, i + 1)
                    })
                    .build(k)
                    .key(format!("filter-condition-remove-{i}"));
                let mut line = row()
                    .gap(6.0)
                    .items_center()
                    .min_w(0.0)
                    .child(connector)
                    .child(column)
                    .child(operator);
                if super::filter_sql::needs_value(extra.operator) {
                    line = line.child(value);
                }
                body = body.child(line.child(remove));
            }
            let explicit = super::filter_sql::has_explicit_logic(state);
            let mut actions = row().gap(6.0).items_center().flex_wrap();
            for option in [
                datazen_ui_api::FilterConnector::And,
                datazen_ui_api::FilterConnector::Or,
            ] {
                let update = move |s: &mut crate::AppState| {
                    if super::filter_sql::panel_owner(s) == Some(owner)
                        && super::filter_sql::panel_open(s)
                        && s.table_loading.is_none()
                        && !super::filter_sql::has_explicit_logic(s)
                    {
                        s.grid.filter_draft_logic = option;
                    }
                };
                let key = format!("filter-logic-{}", option.as_str());
                let active = state.grid.filter_draft_logic == option;
                let mut control =
                    Button::new(t(if option == datazen_ui_api::FilterConnector::And {
                        "filter.and"
                    } else {
                        "filter.or"
                    }))
                    .variant(if active {
                        ButtonVariant::Contrast
                    } else {
                        ButtonVariant::Ghost
                    })
                    .control_size(ControlSize::Small)
                    .disabled(vm.loading || explicit)
                    .on_press(update)
                    .build(k)
                    .key(key.as_str())
                    .checked(active);
                if explicit {
                    control = control.description(t("filter.globalLogicDisabledHint"));
                }
                if !explicit && !vm.loading {
                    control = crate::ui::dialog::focused_enter(control, key, move |s, _| update(s));
                }
                actions = actions.child(control);
            }
            if explicit {
                let reset = move |s: &mut crate::AppState| {
                    if super::filter_sql::panel_owner(s) == Some(owner)
                        && super::filter_sql::panel_open(s)
                        && s.table_loading.is_none()
                    {
                        for row in &mut s.grid.filter_extra {
                            row.connector = None;
                        }
                    }
                };
                let label = t("filter.connectorReset").replace(
                    "{logic}",
                    &state.grid.filter_draft_logic.as_str().to_ascii_uppercase(),
                );
                let key = "filter-connector-reset";
                let button = Button::new(label)
                    .variant(ButtonVariant::Ghost)
                    .control_size(ControlSize::Small)
                    .disabled(vm.loading)
                    .on_press(reset)
                    .build(k)
                    .key(key);
                actions = actions.child(crate::ui::dialog::focused_enter(
                    button,
                    key.into(),
                    move |s, tx| {
                        reset(s);
                        tx.focus(
                            format!("filter-logic-{}", s.grid.filter_draft_logic.as_str()),
                            tx.by_keys(),
                        );
                    },
                ));
            }
            body = body.child(actions.child(add).child(col().grow(1.0))
                .children(super::filter_sql::trigger(state, dark))
                .children(super::native_export::trigger(state, dark, "table-filter-export",
                    crate::components::data_table::data_export_dialog_options::ExportScope::FilteredTable, None))
                .child(hide).child(apply));
            panel =
                panel
                    .child(bar)
                    .children(composer)
                    .children(super::quick_filter::error(state, dark))
                    .children(editor.build_with_body(
                        dark,
                        Some(body.key("filter-body").w_full().px(8.0).py(6.0)),
                    ));
        } else {
            panel = panel
                .child(bar)
                .children(composer)
                .children(super::quick_filter::error(state, dark))
                .children(editor.build(dark));
        }
        panel
    } else {
        bar.h(28.0)
            .child(chip.child(label))
            .child(field.height(24.0).width(220.0).build(dark))
            .child(count)
    }
}

/// Range of rows actually delivered on this page. Unknown/estimated totals
/// never invent a range or an exact count; empty pages have no start offset.
fn delivered_row_range(page: u32, per_page: u32, rows: u32) -> (u64, u64) {
    if rows == 0 {
        return (0, 0);
    }
    let start = u64::from(page) * u64::from(per_page);
    (start + 1, start + u64::from(rows))
}

fn table_data_pager(
    state: &crate::AppState,
    ink: rune::Color,
    muted: rune::Color,
    dark: bool,
    idle_status: Option<El>,
    live_table: bool,
    layer: &mut Vec<El>,
) -> El {
    let grid = &state.grid;
    let (from, to) = delivered_row_range(grid.page(), grid.page_size(), grid.rows);
    let total = match grid.row_count() {
        NativeTableRowCount::Exact(total) => total.to_string(),
        NativeTableRowCount::Estimated(total) => {
            t("pagination.rowCountEstimated").replace("{count}", &total.to_string())
        }
        NativeTableRowCount::Unknown => t("pagination.rowsUnknown").to_owned(),
    };
    let range = format!("{from}–{to} / {total}");
    let mut summary = row()
        .key("table-pager-summary")
        .grow(1.0)
        .min_w(if state.selected_bound_view() {
            48.0
        } else {
            0.0
        })
        .center_y()
        .gap(8.0)
        .child(
            text(range.clone())
                .key("grid-page-range")
                .font(label_style())
                .color(muted)
                .min_w(0.0)
                .truncate()
                .help(range),
        );
    if !live_table && state.selected_bound_table().is_none() && grid.read_only_reason().is_none() {
        summary = summary.child(table_commit_button(ink)).child(
            row()
                .key("rollback-staged")
                .h(24.0)
                .px(8.0)
                .center_y()
                .radius(crate::ui::BUTTON_RADIUS)
                .child(text(t("tableData.rollback")).font(label_style()).color(ink))
                .on_press(|state: &mut crate::AppState| state.rollback_staged_edits()),
        );
    }
    let prev_enabled =
        !state.table_page_size_change_in_flight() && grid.has_page() && grid.page() > 0;
    let next_enabled = state.can_next_table_page();
    let k = crate::ui::kit::kit(dark);
    let step =
        |id: &'static str, glyph: &'static rune::Icon, label: &'static str, enabled: bool| {
            row()
                .key(id)
                .role("button")
                .label(label)
                .help(label)
                .disabled(!enabled)
                .w(32.0)
                .min_w(32.0)
                .h(32.0)
                .center()
                .radius(crate::ui::BUTTON_RADIUS)
                .border(
                    1.0,
                    if enabled {
                        k.c.border_base
                    } else {
                        k.c.border_base.alpha(0.50)
                    },
                )
                .child(rune::icon(glyph, 16.0).color(if enabled { ink } else { muted.alpha(0.50) }))
        };
    let prev = step(
        "page-prev",
        &crate::icons::ICON_CHEVRON_LEFT,
        t("pagination.prev"),
        prev_enabled,
    );
    let prev = if prev_enabled {
        crate::ui::dialog::focused_enter(
            prev.focusable(true)
                .on_press(crate::AppState::prev_table_page),
            "page-prev".into(),
            |state: &mut crate::AppState, _| state.prev_table_page(),
        )
    } else {
        prev
    };
    let next = step(
        "page-next",
        &crate::icons::ICON_CHEVRON_RIGHT,
        t("pagination.next"),
        next_enabled,
    );
    let next = if next_enabled {
        crate::ui::dialog::focused_enter(
            next.focusable(true)
                .on_press(crate::AppState::next_table_page),
            "page-next".into(),
            |state: &mut crate::AppState, _| state.next_table_page(),
        )
    } else {
        next
    };
    let page_label = if fits_empty_page_label(grid.row_count(), grid.rows, grid.page()) {
        t("hub.pages").replace("{n}", "1").replace("{total}", "1")
    } else {
        table_page_text(grid)
    };
    let label_width = rune::memo::layout_size("grid-footer")
        .map_or(120.0, |[width, _]| (width - 292.0).clamp(58.0, 120.0));
    let controls = row()
        .key("table-pager-controls")
        .shrink()
        .center_y()
        .gap(4.0)
        .child(table_page_size_control(state, muted, dark, layer))
        .child(prev)
        .child(
            text(page_label)
                .key("grid-page-label")
                .w(label_width)
                .truncate()
                .align(rune::Align::Center)
                .font(label_style())
                .color(muted),
        )
        .child(next);
    row()
        .key("grid-footer")
        .w_full()
        .min_w(0.0)
        .h(39.0)
        .px(8.0)
        .gap(8.0)
        .center_y()
        .fill(k.c.layer_02)
        .child(summary.children(idle_status.map(|status| status.shrink())))
        .child(controls)
}

fn table_page_size_control(
    state: &crate::AppState,
    muted: rune::Color,
    dark: bool,
    layer: &mut Vec<El>,
) -> El {
    const KEY: &str = "table-page-size";
    let readout = || {
        text(format!(
            "{} {}",
            state.grid.page_size(),
            t("pagination.perPage")
        ))
        .key("grid-page-size-readout")
        .font(label_style())
        .color(muted)
    };
    let Some(lease) = state.table_page_size_control_owner() else {
        return readout();
    };
    let (tab, session, read) = lease;
    let enabled = state.table_loading.is_none()
        && state.commit_loading.is_none()
        && !state.grid.is_editing()
        && state.grid.dirty_cells() == 0;
    if !enabled {
        return readout();
    }
    let labels = ["25", "50", "100", "200", "500"];
    let current = state.grid.page_size().to_string();
    let toggle = move |s: &mut crate::AppState| {
        if s.table_page_size_control_owner() == Some(lease)
            && s.table_loading.is_none()
            && s.commit_loading.is_none()
            && !s.grid.is_editing()
            && s.grid.dirty_cells() == 0
        {
            s.table_page_size_picker = (s.table_page_size_picker != Some(lease)).then_some(lease);
        }
    };
    let select = rune_kit::Select::new(KEY, &labels)
        .width(92.0)
        .appearance(rune_kit::SelectAppearance::Field)
        .label(t("pagination.perPage"))
        .current(Some(&current))
        .open(state.table_page_size_picker == Some(lease))
        .on_toggle(toggle)
        .on_close(move |s: &mut crate::AppState| {
            if s.table_page_size_picker == Some(lease) {
                s.table_page_size_picker = None;
            }
        })
        .on_choose(move |s: &mut crate::AppState, value, _| {
            if s.table_page_size_picker == Some(lease)
                && s.table_page_size_control_owner() == Some(lease)
            {
                s.table_page_size_picker = None;
                if let Ok(size) = value.parse() {
                    s.choose_table_page_size(tab, session, read, size);
                }
            }
        })
        .build(&crate::ui::kit::kit(dark), layer)
        .h(32.0);
    let trigger_key = format!("{KEY}-trigger");
    let select = select.on_key(move |s: &mut crate::AppState, event, tx| {
        // The Select field appends "-trigger" to its control ID. Match that
        // actual focused field even when Escape returned pointer-origin focus.
        if event.key != rune::Key::Enter
            || event.mods != rune::Mods::default()
            || tx.focused() != Some(trigger_key.as_str())
            || s.table_page_size_picker.is_some()
        {
            return false;
        }
        if !tx.key_repeat() {
            toggle(s);
        }
        true
    });
    row()
        .key("grid-page-size-readout")
        .center_y()
        .gap(4.0)
        .child(
            text(t("pagination.perPage"))
                .font(label_style())
                .color(muted),
        )
        .child(select)
}

fn fits_empty_page_label(count: NativeTableRowCount, rows: u32, page: u32) -> bool {
    // Only a delivered empty first page has the single-page display convention.
    matches!(count, NativeTableRowCount::Exact(0)) && rows == 0 && page == 0
}

#[cfg(test)]
mod table_pager_tests {
    use super::{delivered_row_range, fits_empty_page_label, NativeTableRowCount};

    #[test]
    fn only_exact_empty_first_page_uses_single_page_label() {
        use NativeTableRowCount::{Estimated, Exact, Unknown};
        assert!(fits_empty_page_label(Exact(0), 0, 0));
        assert!(!fits_empty_page_label(Exact(0), 0, 1)); // stale/page overshoot
        assert!(!fits_empty_page_label(Exact(0), 1, 0)); // inconsistent read
        assert!(!fits_empty_page_label(Exact(8), 0, 0)); // incomplete page
        assert!(!fits_empty_page_label(Estimated(0), 0, 0));
        assert!(!fits_empty_page_label(Unknown, 0, 0));
    }

    #[test]
    fn range_uses_delivered_rows_not_a_guessed_page_length() {
        assert_eq!(delivered_row_range(0, 25, 1), (1, 1));
        assert_eq!(delivered_row_range(1, 25, 4), (26, 29));
        assert_eq!(delivered_row_range(3, 25, 0), (0, 0));
        let (start, end) = delivered_row_range(u32::MAX, u32::MAX, u32::MAX);
        assert!(start > u64::from(u32::MAX) && end >= start);
    }
}

/// Prev / next paging over the table behind the loaded page, and host job markers.
fn footer(
    state: &crate::AppState,
    ink: rune::Color,
    muted: rune::Color,
    dark: bool,
    live_table: bool,
    layer: &mut Vec<El>,
) -> El {
    let grid = &state.grid;
    let mut footer = row()
        .key("grid-footer")
        .w_full()
        .h(28.0)
        .gap(8.0)
        .center_y();
    if state.commit_loading.is_some() {
        footer = footer.child(
            row()
                .key("commit-loading")
                .h(24.0)
                .px(8.0)
                .center_y()
                .radius(6.0)
                .child(text("Saving…").font(label_style()).color(muted)),
        );
    } else if state.table_loading.is_some() {
        footer = footer.child(
            row()
                .key("table-loading")
                .h(24.0)
                .px(8.0)
                .center_y()
                .radius(6.0)
                .child(text(t("common.loading")).font(label_style()).color(muted)),
        );
    }
    let next_enabled = state.can_next_table_page();
    let next = row()
        .key("page-next")
        .role("button")
        .disabled(!next_enabled)
        .h(24.0)
        .px(8.0)
        .center_y()
        .radius(crate::ui::BUTTON_RADIUS)
        .child(
            text("Next ›")
                .font(label_style())
                .color(if next_enabled { ink } else { muted }),
        );
    let next = if next_enabled {
        next.on_press(|state: &mut crate::AppState| state.next_table_page())
    } else {
        next
    };
    let prev_blocked = state.table_page_size_change_in_flight();
    let prev = row()
        .key("page-prev")
        .role("button")
        .label(t("pagination.prev"))
        .disabled(prev_blocked)
        .h(24.0)
        .px(8.0)
        .center_y()
        .radius(crate::ui::BUTTON_RADIUS)
        .child(
            text("‹ Prev")
                .font(label_style())
                .color(if prev_blocked { muted } else { ink }),
        );
    let prev = if prev_blocked {
        prev
    } else {
        prev.on_press(|state: &mut crate::AppState| state.prev_table_page())
    };
    footer = footer
        .child(prev)
        .child(
            text(table_page_text(grid))
                .key("grid-page-label")
                .font(label_style())
                .color(muted),
        )
        .child(next)
        .child(if state.table_page_size_control_owner().is_some() {
            row()
                .center_y()
                .gap(8.0)
                .child(table_page_size_control(state, muted, dark, layer))
                .child(
                    text(table_count_text(grid))
                        .font(label_style())
                        .color(muted),
                )
        } else {
            text(format!(
                "{} per page · {}",
                grid.page_size(),
                table_count_text(grid)
            ))
            .font(label_style())
            .color(muted)
        });
    if live_table || state.selected_bound_table().is_some() || grid.read_only_reason().is_some() {
        return footer;
    }
    footer = footer.child(table_commit_button(ink)).child(
        row()
            .key("rollback-staged")
            .h(24.0)
            .px(8.0)
            .center_y()
            .radius(crate::ui::BUTTON_RADIUS)
            .child(text(t("tableData.rollback")).font(label_style()).color(ink))
            .on_press(|state: &mut crate::AppState| state.rollback_staged_edits()),
    );
    footer
}

fn table_commit_button(ink: rune::Color) -> El {
    let label = t("tableData.commit");
    crate::ui::dialog::focused_enter(
        row()
            .key("commit-staged")
            .role("button")
            .label(label)
            .focusable(true)
            .h(24.0)
            .px(8.0)
            .center_y()
            .radius(crate::ui::BUTTON_RADIUS)
            .child(text(label).font(label_style()).color(ink))
            .on_press_tx(crate::AppState::request_table_commit),
        "commit-staged".into(),
        crate::AppState::request_table_commit,
    )
}

fn header_row(
    grid: &DataGrid,
    slot: GridSlot,
    ink: rune::Color,
    paint: CellPaint,
    header_h: f32,
) -> El {
    let gp = palette::grid_palette(paint.dark);
    let k = crate::ui::kit::kit(paint.dark);
    let mut line = row()
        .key(slot.key("data-grid-header"))
        .h(header_h)
        .w_full()
        .fill(if paint.query_result || paint.catalog_view {
            k.c.layer_02
        } else {
            gp.header_bg
        });
    if paint.query_result || paint.catalog_view {
        line = line.border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base);
    }
    if paint.show_row_numbers {
        let gutter = row()
            .key(slot.key("head-rownum"))
            .w(GUTTER_W)
            .h(header_h)
            .px(6.0)
            .center_y()
            .child(text("#").font(label_style()).color(
                if paint.query_result || paint.catalog_view {
                    k.c.text_faint
                } else {
                    ink
                },
            ));
        let gutter = if paint.query_result || paint.catalog_view {
            gutter
                .justify_center()
                .fill(k.c.layer_02)
                .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_base)
        } else {
            gutter.fill(gp.header_gutter_bg)
        };
        line = line.child(paint.pin_gutter(gutter));
    }
    let mut cursor = 0u32;
    for display in paint.columns(grid) {
        let Some(raw) = grid.displayed_raw(display) else {
            continue;
        };
        if display > cursor {
            line = line.child(el().w(grid.span_width(cursor, display)).h(header_h));
        }
        line = line.child(header_cell(
            grid,
            slot,
            (display, raw),
            ink,
            paint,
            header_h,
        ));
        cursor = display + 1;
    }
    if cursor < grid.displayed_count() {
        line = line.child(
            el().w(grid.span_width(cursor, grid.displayed_count()))
                .h(header_h),
        );
    }
    line
}

fn paint_row(
    state: &crate::AppState,
    grid: &DataGrid,
    slot: GridSlot,
    row_index: u32,
    ink: rune::Color,
    paint: CellPaint,
) -> El {
    let cols = paint.columns(grid);
    #[cfg(test)]
    let temporal_receipt = super::temporal_paint::current_receipt(state, grid, slot);
    let gp = palette::grid_palette(paint.dark);
    let mut line = row()
        .key(slot.key(&format!("grid-row-{row_index}")))
        .role("row")
        .h(paint.row_height);
    let row_selected = grid.is_row_selected(row_index);
    let k = crate::ui::kit::kit(paint.dark);
    let background = paint.row_background(row_index, gp);
    let view_row_color = if row_selected {
        background.mix(k.c.bg_accent, if paint.dark { 0.20 } else { 0.15 })
    } else {
        background
    };
    if paint.catalog_view {
        line = line.fill(view_row_color);
    }
    if paint.show_row_numbers {
        // The existing A4 numbering stays global and 1-based.
        let num = grid
            .page()
            .saturating_mul(grid.page_size())
            .saturating_add(row_index + 1);
        let number_ink = if !paint.query_result && !paint.catalog_view {
            ink
        } else if row_selected {
            k.c.bg_accent
        } else {
            k.c.text_faint
        };
        let mut gutter = row()
            .key(slot.key(&format!("rownum-{row_index}")))
            .role("rowheader")
            .w(GUTTER_W)
            .h(paint.row_height)
            .px(6.0)
            .center_y()
            .fill(if row_selected {
                gp.selected
            } else {
                gp.gutter_bg
            })
            .child(text(num.to_string()).font(label_style()).color(number_ink));
        if slot == GridSlot::Result {
            gutter = gutter
                .justify_center()
                .fill(if row_selected {
                    gp.selected
                } else {
                    paint.row_background(row_index, gp)
                })
                .border_sides(
                    [0.0, 1.0, 0.0, 0.0],
                    k.alpha(k.c.border_base, RESULT_COLUMN_BORDER_OPACITY),
                )
                .on_press_tx(move |state: &mut crate::AppState, tx| {
                    if let Some(grid) = state.result_grid.as_mut() {
                        grid.select_row(row_index);
                        state.result_focused = true;
                        state.sql.focused = false;
                        tx.focus("result-data-grid-scroll", tx.by_keys());
                    }
                });
        } else if paint.catalog_view {
            gutter = gutter
                .justify_center()
                .fill(view_row_color)
                .border_sides([0.0, 1.0, 0.0, 0.0], k.alpha(k.c.border_base, 0.30))
                .on_press_tx(move |state: &mut crate::AppState, tx| {
                    state.grid.select_row_with_modifiers(
                        row_index,
                        tx.mods().cmd || tx.mods().ctrl,
                        tx.mods().shift,
                    );
                });
        } else if slot == GridSlot::Table {
            gutter = gutter.on_press_tx(move |state: &mut crate::AppState, tx| {
                state.grid.select_row_with_modifiers(
                    row_index,
                    tx.mods().cmd || tx.mods().ctrl,
                    tx.mods().shift,
                );
                tx.focus("data-grid-scroll", tx.by_keys());
            });
        }
        line = line.child(paint.pin_gutter(gutter));
    }
    let mut cursor = 0u32;
    for display in cols {
        let Some(raw) = grid.displayed_raw(display) else {
            continue;
        };
        if display > cursor {
            line = line.child(el().w(grid.span_width(cursor, display)).h(paint.row_height));
        }
        line = line.child(cell(
            state,
            grid,
            slot,
            row_index,
            (display, raw),
            ink,
            paint,
            #[cfg(test)]
            temporal_receipt,
        ));
        cursor = display + 1;
    }
    if cursor < grid.displayed_count() {
        line = line.child(
            el().w(grid.span_width(cursor, grid.displayed_count()))
                .h(paint.row_height),
        );
    }
    line
}

fn header_cell(
    grid: &DataGrid,
    slot: GridSlot,
    (display, col_index): (u32, u32),
    ink: rune::Color,
    paint: CellPaint,
    header_h: f32,
) -> El {
    let name = grid
        .column_name(col_index)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("c{col_index}"));
    // This is the sort echoed with the painted rows, never a pending request
    // or the configured implicit primary-key order.
    let direction = grid
        .sort()
        .filter(|&(col, _)| col == col_index)
        .map(|(_, descending)| descending);
    let w = paint.column_width(grid, display, col_index);
    let (left_pad, right_pad) = if paint.catalog_view {
        (12.0, 6.0)
    } else if paint.query_result {
        (12.0, 12.0)
    } else {
        (TABLE_HEADER_PAD, TABLE_HEADER_PAD)
    };
    let sort_label_room = w - left_pad - right_pad - TABLE_SORT_SLOT - TABLE_SORT_GAP;
    // A 40px persisted width cannot spare the whole indicator slot without
    // hiding the label. Keep its previous inline cue and still expose a11y.
    let show_glyph = paint.sqlite_sort_indicators && sort_label_room >= TABLE_SORT_MIN_LABEL;
    let label = match (show_glyph, direction) {
        (false, Some(true)) => format!("{name} ↓"),
        (false, Some(false)) => format!("{name} ↑"),
        _ => name.clone(),
    };
    let sql_type = grid_column_type(grid, slot, col_index);
    let content = if paint.query_result || sql_type.is_some() || show_glyph {
        let block = if show_glyph {
            col().w(sort_label_room)
        } else {
            col().w_full()
        };
        let title_ink = if paint.query_result || paint.catalog_view {
            crate::ui::kit::kit(paint.dark).c.text_muted
        } else {
            ink
        };
        let mut title = text(label)
            .font(TextStyle::new(12.0, 500.0).lh(16.0))
            .color(title_ink)
            .truncate();
        if show_glyph {
            title = title.help(name.clone());
        }
        let mut block = block.min_w(0.0).child(title);
        if let Some(ty) = sql_type {
            let mut type_label = text(ty)
                .key(slot.key(&format!("head-type-{col_index}")))
                .font(TextStyle::new(11.0, 400.0).lh(16.0).mono())
                .color(palette::table_header_type_ink(ty, paint.dark))
                .truncate();
            if show_glyph {
                type_label = type_label.help(ty.to_owned());
            }
            block = block.child(type_label);
        }
        block
    } else {
        text(label).font(label_style()).color(ink)
    };
    let mut cell = row()
        .key(slot.key(&format!("head-{col_index}")))
        .role("columnheader")
        .w(w)
        .h(header_h)
        .pl(left_pad)
        .pr(right_pad)
        .center_y()
        .child(content);
    if slot == GridSlot::Result {
        let k = crate::ui::kit::kit(paint.dark);
        cell = cell
            .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_base)
            .child(result_column_resize(
                col_index,
                name.clone(),
                k.c.border_focus,
            ));
    } else {
        if paint.catalog_view {
            let k = crate::ui::kit::kit(paint.dark);
            cell = cell.border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_base);
        }
        if let Some(owner) = paint.column_resize_lease {
            cell = cell.child(super::view_grid_controls::column_resize(
                owner,
                col_index,
                name.clone(),
                paint.dark,
            ));
        }
    }
    if paint.sqlite_sort_indicators {
        cell = cell
            .label(name)
            .sorted(direction.map(|descending| !descending));
    }
    if show_glyph {
        let (glyph, state) = match direction {
            None => (&ICON_ARROW_UP_DOWN, "neutral"),
            Some(false) => (&ICON_ARROW_UP_NARROW_WIDE, "ascending"),
            Some(true) => (&ICON_ARROW_DOWN_WIDE_NARROW, "descending"),
        };
        cell = cell.gap(TABLE_SORT_GAP).child(
            row()
                .size(TABLE_SORT_SLOT, TABLE_SORT_SLOT)
                .center()
                .a11y_hidden()
                .child(
                    rune::icon(glyph, TABLE_SORT_GLYPH)
                        .key(format!("head-sort-{state}-{col_index}"))
                        .color(palette::sqlite_header_sort_ink(
                            paint.dark,
                            direction.is_some(),
                        ))
                        .a11y_hidden(),
                ),
        );
    }
    if slot == GridSlot::Table {
        cell = cell.on_press(move |state: &mut crate::AppState| state.cycle_sort(col_index));
    }
    if let Some(lease) = paint.column_header_lease {
        cell = cell.on_secondary_press(move |state: &mut crate::AppState, press, _| {
            freeze::open(state, lease, display, press);
        });
    }
    if paint.is_pinned(display) && paint.catalog_view {
        cell = cell.fill(crate::ui::kit::kit(paint.dark).c.layer_02);
    } else if paint.is_pinned(display) {
        cell = cell.fill(palette::grid_palette(paint.dark).frozen_bg);
    }
    paint.pin(cell, grid, display)
}

fn result_column_resize(column: u32, name: String, highlight: rune::Color) -> El {
    el().key(format!("result-head-resize-{column}"))
        .pin(None, Some(0.0), Some(0.0), Some(0.0))
        .w(6.0)
        .role("separator")
        .label(name)
        .hover(highlight.alpha(0.45))
        .on_drag(move |state: &mut crate::AppState, drag, _| {
            let Some(grid) = state.result_grid.as_mut() else {
                return;
            };
            match drag.phase {
                rune::Phase::Down => drag.data = grid.col_w(column),
                rune::Phase::Up if drag.cancelled() => {
                    grid.set_col_w(column, drag.data.round() as u32)
                }
                _ => grid.set_col_w(column, (drag.data + drag.dx).max(60.0).round() as u32),
            }
        })
}

/// A hit can be a text child of a cell. Resolve the enclosing key in the
/// presented tree instead of inferring a column from scroll offsets.
fn table_cell_at(hit: &rune::Picked) -> Option<(u32, u32)> {
    hit.path().rsplit('/').find_map(|part| {
        let (row, col) = part.strip_prefix("cell-")?.split_once('-')?;
        Some((row.parse().ok()?, col.parse().ok()?))
    })
}

fn cell(
    state: &crate::AppState,
    grid: &DataGrid,
    slot: GridSlot,
    row_index: u32,
    (display, col_index): (u32, u32),
    ink: rune::Color,
    paint: CellPaint,
    #[cfg(test)] temporal_receipt: Option<&super::temporal_paint::QualifiedReceipt>,
) -> El {
    let dark = paint.dark;
    let selected = grid.covers(row_index, col_index);
    let active = selected && !grid.is_row_selection() && grid.focus == (row_index, col_index);
    let frozen = paint.is_pinned(display);
    let current_hit = grid.is_current_find_hit(row_index, col_index);
    let any_hit = grid.is_find_hit(row_index, col_index);
    let gp = palette::grid_palette(dark);
    use crate::views::result_workspace::live_write;
    let pending_text = (slot == GridSlot::Result)
        .then(|| live_write::pending_text(state, row_index, col_index))
        .flatten();
    let fill = if pending_text.is_some() {
        let k = crate::ui::kit::kit(dark);
        k.alpha(k.c.warning.bg, 0.3)
    } else if current_hit {
        gp.find_current
    } else if any_hit {
        gp.find_hit
    } else if paint.catalog_view && selected {
        let k = crate::ui::kit::kit(dark);
        paint
            .row_background(row_index, gp)
            .mix(k.c.bg_accent, if dark { 0.20 } else { 0.15 })
    } else if active {
        gp.active
    } else if selected {
        gp.selected
    } else if frozen && !paint.catalog_view {
        gp.frozen_cell
    } else {
        paint.row_background(row_index, gp)
    };
    let w = paint.column_width(grid, display, col_index);
    let mut box_el = row()
        .key(slot.key(&format!("cell-{row_index}-{col_index}")))
        .role("gridcell")
        .w(w)
        .h(paint.row_height)
        .px(if slot == GridSlot::Result { 10.0 } else { 8.0 })
        .center_y()
        .fill(fill);
    if paint.catalog_view {
        let k = crate::ui::kit::kit(dark);
        box_el = box_el.border_sides([0.0, 1.0, 0.0, 0.0], k.alpha(k.c.border_base, 0.30));
    }
    if let Some(lease) = paint
        .table_header_lease
        .filter(|_| grid.has_loaded_cell(row_index, col_index))
    {
        box_el = box_el.on_secondary_press(move |state: &mut crate::AppState, point, tx| {
            freeze::open_cell(
                state,
                lease,
                row_index,
                display,
                col_index,
                point,
                tx.focused() == Some("data-grid-scroll"),
            );
        });
    }
    if slot == GridSlot::Table {
        let middle = paint
            .table_header_lease
            .filter(|_| super::quick_look::may_have_middle(grid, row_index, col_index))
            .map(|lease| (lease, grid.detail_row_owner()));
        if middle.is_some() {
            box_el = box_el.pointer_buttons([rune::PointerButton::Middle]);
        }
        box_el = box_el
            .on_press_tx(move |state: &mut crate::AppState, tx| {
                if tx.button() != rune::PointerButton::Primary {
                    return;
                }
                state.grid.click_cell(row_index, col_index, tx.mods().shift);
                if let Some(lease) = paint.table_header_lease {
                    super::detail::focus_grid_from_cell(state, lease, row_index, col_index, tx);
                }
                if let Some(lease) = paint.table_close_lease {
                    super::close_tab::focus_from_cell(state, lease, row_index, col_index, tx);
                }
            })
            .on_drag(move |state: &mut crate::AppState, drag, tx| {
                use rune::{Phase, PointerButton};
                if tx.button() != PointerButton::Primary {
                    if tx.button() == PointerButton::Middle
                        && drag.phase == Phase::Down
                        && !drag.cancelled()
                    {
                        if let Some((lease, selection)) = middle {
                            super::detail::open_grid_middle(
                                state, lease, row_index, display, col_index, selection, tx,
                            );
                        }
                    }
                    return;
                }
                if drag.phase == Phase::Down {
                    // A disappearing virtualized press has no cell callback.
                    // Do not let its saved selection be reused by a new drag.
                    state.grid.finish_cell_drag(true);
                    return;
                }
                if state.grid.cancel_table_drag_if_needed(true) {
                    return;
                }
                if drag.cancelled() {
                    state.grid.finish_cell_drag(true);
                    return;
                }
                // Match Rune's click slop so small pointer jitter preserves
                // both plain click and double-click into the editor.
                if drag.data == 0.0 {
                    const CLICK_SLOP: f32 = 4.0;
                    if drag.dx.abs().max(drag.dy.abs()) <= CLICK_SLOP
                        || !state.grid.begin_cell_drag(row_index, col_index)
                    {
                        return;
                    }
                    drag.data = 1.0;
                }
                let [x, y] = drag.window_point();
                let finished = drag.phase == Phase::Up;
                tx.element_at_in(
                    "data-grid-scroll",
                    x,
                    y,
                    move |state: &mut crate::AppState, hit, _| {
                        if let Some((end_row, end_col)) = hit.as_ref().and_then(table_cell_at) {
                            state.grid.extend_cell_drag(end_row, end_col);
                        }
                        if finished {
                            state.grid.finish_cell_drag(false);
                        }
                    },
                );
            })
            .on_double_press_tx(move |state: &mut crate::AppState, tx| {
                if tx.mods().shift {
                    return;
                }
                if state.grid.is_row_selection() || state.grid.focus() != (row_index, col_index) {
                    state.grid.select(row_index, col_index);
                }
                if !state.grid.editing {
                    if state.selected_bound_view() {
                        state.grid.view_read_only_tip_until = Some(tx.clock() + 3.0);
                    } else {
                        super::input::begin_cell_edit(&mut state.grid, tx);
                    }
                }
            });
    } else if slot == GridSlot::Result {
        let k = crate::ui::kit::kit(dark);
        let edge = k.alpha(k.c.border_base, RESULT_COLUMN_BORDER_OPACITY);
        box_el = box_el.border_sides([0.0, 1.0, 0.0, 0.0], edge).on_press_tx(
            move |state: &mut crate::AppState, tx| {
                if let Some(grid) = state.result_grid.as_mut() {
                    grid.click_cell(row_index, col_index, tx.mods().shift);
                    state.result_focused = true;
                    state.sql.focused = false;
                    tx.focus("result-data-grid-scroll", false);
                }
            },
        );
        if live_write::editable_column(state, col_index) {
            box_el = box_el.on_double_press_tx(move |state, tx| {
                live_write::start_edit(state, tx, row_index, col_index);
            });
        }
        if let Some(editor) =
            live_write::editor(state, row_index, col_index, w, paint.row_height, dark)
        {
            return box_el.child(editor);
        }
    }
    box_el = paint.pin(box_el, grid, display);
    if active && grid.editing {
        if slot == GridSlot::Table {
            if let Some(editor) =
                super::temporal_edit::editor(state, grid, col_index, w, paint.row_height, dark)
            {
                return box_el.child(editor);
            }
        }
        box_el.child(
            TextField::new(slot.key("grid-editor"), &grid.editor)
                .label(
                    grid.column_name(col_index)
                        .unwrap_or(t("dataTable.tableLabel")),
                )
                .height(paint.row_height - 4.0)
                .text_style(editor_font())
                .width((w - 16.0).max(24.0))
                .on_edit(|state: &mut crate::AppState| &mut state.grid.editor)
                .on_key(|state: &mut crate::AppState, key, tx| {
                    if matches!(key.key, rune::Key::Escape) {
                        state.grid.cancel_edit();
                        tx.return_focus("data-grid-scroll", tx.by_keys());
                        true
                    } else {
                        false
                    }
                })
                .on_submit(|state: &mut crate::AppState, tx| {
                    state.commit_grid_edit();
                    tx.return_focus("data-grid-scroll", tx.by_keys());
                })
                .build(dark),
        )
    } else {
        let sql_null = match slot {
            GridSlot::Table => grid.is_table_null(row_index, col_index),
            GridSlot::Result => {
                pending_text.is_none()
                    && grid.is_result_null(grid.original_row(row_index), col_index)
            }
            GridSlot::SyncPreview => false,
        };
        let raw = pending_text.unwrap_or_else(|| grid.cell(row_index, col_index));
        let number_ink = if slot == GridSlot::Result {
            grid.query_column_type(col_index)
                .filter(|_| !raw.is_empty())
                .filter(|ty| {
                    crate::support::cell_types::resolve_cell_type(Some(ty), None)
                        == crate::support::cell_types::CellType::Number
                })
                .map(|ty| palette::table_header_type_ink(ty, dark))
        } else {
            paint
                .sqlite_number_ink
                .filter(|_| !raw.is_empty() && grid.is_declared_numeric(col_index))
        };
        // Only paint the label/help, never the model, clipboard or editor.
        let custom_presented = (slot == GridSlot::Table)
            .then(|| super::native_column_presentation::present_cell(state, row_index, col_index))
            .flatten();
        let legacy_presented = (slot == GridSlot::Table && paint.time_display_current)
            .then(|| {
                grid.time_display_accepted
                    .as_ref()?
                    .utc_label(grid, row_index, col_index, &raw)
            })
            .flatten();
        #[cfg(test)]
        let legacy_presented = legacy_presented
            .or_else(|| temporal_receipt?.utc_label(grid, row_index, col_index, &raw));
        let raw = match custom_presented {
            Some(formatted) => {
                box_el = box_el.help(raw.clone());
                formatted
            }
            None => match legacy_presented {
                Some(utc) => {
                    box_el = box_el.help(format!("UTC: {utc}"));
                    utc
                }
                None => raw,
            },
        };
        let length = if sql_null { 4 } else { raw.len() };
        let mut label = if sql_null {
            text("NULL")
                .font(label_style().italic())
                .color(crate::ui::kit::kit(dark).c.text_faint)
        } else {
            text(raw)
                .font(if paint.catalog_view {
                    TextStyle::new(14.0, 400.0)
                } else {
                    label_style()
                })
                .color(number_ink.unwrap_or(ink))
        };
        if paint.catalog_view {
            label = label.min_w(0.0).truncate();
        }
        if slot == GridSlot::Table && grid.has_staged_row_deletion(row_index) {
            label = label.strike(0, length, None);
        }
        if number_ink.is_some() {
            label = label.key(slot.key("table-cell-number-value"));
        }
        // When row numbers are hidden, retain the row-select target at
        // the trailing edge without splitting the cell's painted background.
        if slot == GridSlot::Table
            && !paint.show_row_numbers
            && display + 1 == grid.displayed_count()
            && paint.last_column_extra > 0.0
        {
            box_el = box_el.child(
                el().key(format!("grid-row-background-{row_index}"))
                    .pin(None, Some(0.0), Some(0.0), Some(0.0))
                    .w(paint.last_column_extra.min(12.0))
                    .hover(gp.selected)
                    .a11y_hidden()
                    .on_press_tx(move |state: &mut crate::AppState, tx| {
                        state.grid.select_row_with_modifiers(
                            row_index,
                            tx.mods().cmd || tx.mods().ctrl,
                            tx.mods().shift,
                        );
                    }),
            );
        }
        box_el.child(label)
    }
}

pub(super) fn label_style() -> TextStyle {
    TextStyle::new(12.0, 400.0)
}

fn editor_font() -> TextStyle {
    TextStyle::new(12.0, 400.0)
}
