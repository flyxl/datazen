use super::*;
pub(super) fn header_row(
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

pub(super) fn paint_row(
    state: &crate::AppState,
    grid: &DataGrid,
    slot: GridSlot,
    row_index: u32,
    ink: rune::Color,
    paint: CellPaint,
) -> El {
    let cols = paint.columns(grid);
    #[cfg(test)]
    let temporal_receipt = crate::data_grid::temporal_paint::current_receipt(state, grid, slot);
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
    let show_glyph = paint.file_sort_indicators && sort_label_room >= TABLE_SORT_MIN_LABEL;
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
            .font(crate::ui::typography::SMALL_MEDIUM)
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
            cell = cell.child(crate::data_grid::view_grid_controls::column_resize(
                owner,
                col_index,
                name.clone(),
                paint.dark,
            ));
        }
    }
    if paint.file_sort_indicators {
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
                        .color(palette::file_header_sort_ink(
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
    #[cfg(test)] temporal_receipt: Option<&crate::data_grid::temporal_paint::QualifiedReceipt>,
) -> El {
    let dark = paint.dark;
    let selected = grid.covers(row_index, col_index);
    let active = selected && !grid.is_row_selection() && grid.focus == (row_index, col_index);
    let frozen = paint.is_pinned(display);
    let current_hit = grid.is_current_find_hit(row_index, col_index);
    let any_hit = grid.is_find_hit(row_index, col_index);
    let gp = palette::grid_palette(dark);
    use crate::data_grid::result_edit;
    let pending_text = (slot == GridSlot::Result)
        .then(|| result_edit::pending_text(state, row_index, col_index))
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
            .filter(|_| crate::data_grid::quick_look::may_have_middle(grid, row_index, col_index))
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
                    crate::data_grid::detail::focus_grid_from_cell(
                        state, lease, row_index, col_index, tx,
                    );
                }
                if let Some(lease) = paint.table_close_lease {
                    crate::data_grid::close_tab::focus_from_cell(
                        state, lease, row_index, col_index, tx,
                    );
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
                            crate::data_grid::detail::open_grid_middle(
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
                        crate::data_grid::input::begin_cell_edit(&mut state.grid, tx);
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
        if result_edit::editable_type(state, col_index).is_some() {
            box_el = box_el.on_double_press_tx(move |state, tx| {
                result_edit::start_edit(state, tx, row_index, col_index);
            });
        }
        if let Some(editor) =
            result_edit::editor(state, row_index, col_index, w, paint.row_height, dark)
        {
            return box_el.child(editor);
        }
    }
    box_el = paint.pin(box_el, grid, display);
    if active && grid.editing {
        if slot == GridSlot::Table {
            if let Some(editor) = crate::data_grid::temporal_edit::editor(
                state,
                grid,
                col_index,
                w,
                paint.row_height,
                dark,
            ) {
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
                .text_style(label_style())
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
                .file_number_ink
                .filter(|_| !raw.is_empty() && grid.is_declared_numeric(col_index))
        };
        // Only paint the label/help, never the model, clipboard or editor.
        let custom_presented = (slot == GridSlot::Table)
            .then(|| {
                crate::data_grid::native_column_presentation::present_cell(
                    state, row_index, col_index,
                )
            })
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
