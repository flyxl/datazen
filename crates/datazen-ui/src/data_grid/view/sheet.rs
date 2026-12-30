use super::cells::{header_row, paint_row};
use super::*;
use crate::ui::layout::Flexible;
use crate::ui::typography::KitText;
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
            k.muted_text(t("dataTable.empty"), k.ty.small)
                .key("data-grid-empty-text"),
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
pub(super) fn sheet(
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
    let header = header_row(grid, slot, paint, header_h);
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
            crate::ui::layout::full_row(if filtered {
                "result-find-no-matches"
            } else {
                "result-grid-empty"
            })
            .h(EMPTY_QUERY_RESULT_HEIGHT)
            .justify_center()
            .center_y()
            .role("status")
            .child(crate::ui::typography::secondary(
                k,
                t(if filtered {
                    "resultFind.noRows"
                } else {
                    "sqlFile.noResults"
                }),
            )),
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
                .on_press(move |state: &mut crate::AppState, tx: &mut rune::Tx| {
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
    let viewport = crate::ui::layout::full_column(scroll_key);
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
                crate::data_grid::detail::owns_grid_space(state, lease, ev, tx)
                    && crate::app_key(state, ev, tx)
            })
    } else {
        viewport
    };
    let viewport = match fixed_height {
        Some(height) => viewport.h(height),
        None => viewport.flex_height(),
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
