use crate::ui::prelude::*;
use datazen_ui_api::native_dashboard_layout::{self, Placement, Request, WidgetLayout};
use datazen_ui_api::NativeDashboardWidgetIdentity;
use rune::{Key, KeyEvent, Phase};

use crate::{i18n::t, state_def::AppState};

pub(in crate::views) const GRID_COLUMNS: u32 = 12;
const DRAG_WIDGET_STEP: f32 = 160.0;
const RESIZE_UNIT: f32 = 80.0;

pub(in crate::views) fn grid_rows(
    widgets: &[NativeDashboardWidgetIdentity],
    columns: usize,
) -> Vec<Vec<usize>> {
    grid_rows_by(widgets.len(), columns, |index| {
        let layout = widgets[index].layout;
        (layout.y, layout.x)
    })
}

pub(super) fn grid_rows_by(
    len: usize,
    columns: usize,
    position: impl Fn(usize) -> (u32, u32),
) -> Vec<Vec<usize>> {
    if columns <= 1 {
        return (0..len).map(|index| vec![index]).collect();
    }
    let mut order = (0..len).collect::<Vec<_>>();
    order.sort_by_key(|index| {
        let (y, x) = position(*index);
        (y, x, *index)
    });
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut row_y = None;
    for index in order {
        let y = position(index).0;
        if row_y.is_some_and(|current| current != y) {
            rows.push(std::mem::take(&mut row));
        }
        row_y = Some(y);
        row.push(index);
    }
    if !row.is_empty() {
        rows.push(row);
    }
    rows
}

pub(super) fn grid_width(widget: &NativeDashboardWidgetIdentity, columns: usize) -> u32 {
    if columns <= 1 {
        GRID_COLUMNS
    } else {
        widget.layout.w.clamp(3, GRID_COLUMNS)
    }
}

pub(in crate::views) fn width_points(
    available: f32,
    widget: &NativeDashboardWidgetIdentity,
    columns: usize,
    gap: f32,
) -> f32 {
    width_for_span(available, grid_width(widget, columns), gap)
}

pub(super) fn width_for_span(available: f32, span: u32, gap: f32) -> f32 {
    let track = (available - gap * (GRID_COLUMNS - 1) as f32).max(0.0) / GRID_COLUMNS as f32;
    (track * span as f32 + gap * span.saturating_sub(1) as f32).max(0.0)
}

/// The same saved layout and measured content box for every real Dashboard.
pub(super) fn board_grid<T>(
    widgets: &[T],
    placement: impl Fn(&T) -> WidgetLayout,
    mut tile: impl FnMut(&T, usize) -> El,
    add: Option<El>,
) -> El {
    const GRID: &str = "dashboard-exact-grid";
    const GAP: f32 = 12.0;
    let measured_width = rune::memo::layout_with(GRID, |rect| rect[2]);
    let (responsive_columns, _) =
        crate::views::dashboards_workflows::dashboard_column_geometry(measured_width);
    let grid_width = measured_width
        .filter(|width| width.is_finite() && *width > 0.0)
        .unwrap_or(420.0);
    let columns = if responsive_columns <= 1 {
        1
    } else {
        GRID_COLUMNS as usize
    };
    let mut grid = crate::ui::layout::flexible_column(GRID).gap(GAP);
    for indices in grid_rows_by(widgets.len(), columns, |index| {
        let layout = placement(&widgets[index]);
        (layout.y, layout.x)
    }) {
        let mut grid_row = row().fit_width().gap(GAP);
        for index in indices {
            let widget = &widgets[index];
            let layout = placement(widget);
            let span = if columns <= 1 {
                GRID_COLUMNS
            } else {
                layout.w.clamp(3, GRID_COLUMNS)
            };
            grid_row = grid_row.child(
                tile(widget, index)
                    .w(width_for_span(grid_width, span, GAP))
                    .min_w(0.0)
                    .min_h(layout.h.clamp(2, 12) as f32 * 80.0),
            );
        }
        grid = grid.child(grid_row);
    }
    grid.extend_children(add);
    grid
}

fn placements(widgets: &[NativeDashboardWidgetIdentity]) -> Vec<Placement> {
    widgets
        .iter()
        .map(|widget| Placement {
            widget_id: widget.id.clone(),
            layout: widget.layout,
        })
        .collect()
}

fn publish(state: &mut AppState, board_id: &str, expected: &[Placement], next: Vec<Placement>) {
    if next == expected {
        return;
    }
    match state.desktop.set_native_dashboard_layout(Request {
        board_id: board_id.to_owned(),
        expected: expected.to_vec(),
        placements: next,
    }) {
        Ok(()) => state.widget_error = None,
        Err(_) => state.widget_error = Some(t("dashboard.layoutSaveFailed").to_owned()),
    }
}

fn moved(
    widgets: &[NativeDashboardWidgetIdentity],
    widget_id: &str,
    offset: i32,
) -> Option<Vec<Placement>> {
    let expected = placements(widgets);
    let from = expected
        .iter()
        .position(|entry| entry.widget_id == widget_id)?;
    let to = (from as i32 + offset).clamp(0, expected.len().saturating_sub(1) as i32) as usize;
    if from == to {
        return Some(expected);
    }
    let mut ordered = expected.clone();
    let moved = ordered.remove(from);
    ordered.insert(to, moved);
    native_dashboard_layout::repack(ordered, GRID_COLUMNS)
}

fn resized(
    widgets: &[NativeDashboardWidgetIdentity],
    widget_id: &str,
    width_delta: i32,
    height_delta: i32,
) -> Option<Vec<Placement>> {
    let expected = placements(widgets);
    let mut next = expected.clone();
    let target = next.iter_mut().find(|entry| entry.widget_id == widget_id)?;
    target.layout = WidgetLayout {
        x: target.layout.x,
        y: target.layout.y,
        w: (target.layout.w as i32 + width_delta).clamp(3, GRID_COLUMNS as i32) as u32,
        h: (target.layout.h as i32 + height_delta).clamp(2, 12) as u32,
    };
    native_dashboard_layout::repack(next, GRID_COLUMNS)
}

fn move_action(
    state: &mut AppState,
    board_id: &str,
    widgets: &[NativeDashboardWidgetIdentity],
    widget_id: &str,
    offset: i32,
) {
    let expected = placements(widgets);
    if let Some(next) = moved(widgets, widget_id, offset) {
        publish(state, board_id, &expected, next);
    }
}

fn resize_action(
    state: &mut AppState,
    board_id: &str,
    widgets: &[NativeDashboardWidgetIdentity],
    widget_id: &str,
    width_delta: i32,
    height_delta: i32,
) {
    let expected = placements(widgets);
    if let Some(next) = resized(widgets, widget_id, width_delta, height_delta) {
        publish(state, board_id, &expected, next);
    }
}

pub(in crate::views) fn controls(
    board_id: &str,
    widgets: &[NativeDashboardWidgetIdentity],
    widget: &NativeDashboardWidgetIdentity,
    index: usize,
    k: &Kit,
) -> El {
    let mut controls =
        crate::ui::layout::aligned_row(format!("dashboard-layout-controls-{}", widget.id), 4.0);

    if index > 0 {
        let board = board_id.to_owned();
        let snapshot = widgets.to_vec();
        let id = widget.id.clone();
        controls = controls.child(
            crate::ui::button::regular("↑", ButtonVariant::Ghost)
                .on_press(move |state: &mut AppState| {
                    move_action(state, &board, &snapshot, &id, -1)
                })
                .build_keyed(k, format!("dashboard-layout-up-{}", widget.id))
                .label(t("dashboard.moveUp"))
                .help(t("dashboard.moveUp")),
        );
    }
    if index + 1 < widgets.len() {
        let board = board_id.to_owned();
        let snapshot = widgets.to_vec();
        let id = widget.id.clone();
        controls = controls.child(
            crate::ui::button::regular("↓", ButtonVariant::Ghost)
                .on_press(move |state: &mut AppState| move_action(state, &board, &snapshot, &id, 1))
                .build_keyed(k, format!("dashboard-layout-down-{}", widget.id))
                .label(t("dashboard.moveDown"))
                .help(t("dashboard.moveDown")),
        );
    }

    let board = board_id.to_owned();
    let snapshot = widgets.to_vec();
    let id = widget.id.clone();
    controls = controls.child(
        crate::ui::button::hinted_action(
            format!("dashboard-layout-drag-{}", widget.id),
            t("dashboard.moveWidget"),
        )
        .focus_ring(2.0, 2.0, k.c.border_focus)
        .px(6.0)
        .py(3.0)
        .border(1.0, k.c.border_base)
        .on_drag(
            move |state: &mut AppState, drag: &mut rune::Drag, _tx: &mut Tx| {
                if drag.phase != Phase::Up || drag.cancelled() {
                    return;
                }
                let offset = (drag.dy / DRAG_WIDGET_STEP).round() as i32;
                if offset != 0 {
                    move_action(state, &board, &snapshot, &id, offset);
                }
            },
        )
        .child(typography::caption(k, "⠿")),
    );

    let board = board_id.to_owned();
    let snapshot = widgets.to_vec();
    let id = widget.id.clone();
    let keyboard_board = board_id.to_owned();
    let keyboard_snapshot = widgets.to_vec();
    let keyboard_id = widget.id.clone();
    controls.child(
        crate::ui::button::hinted_action(
            format!("dashboard-layout-resize-{}", widget.id),
            t("dashboard.resizeWidget"),
        )
        .focus_ring(2.0, 2.0, k.c.border_focus)
        .px(6.0)
        .py(3.0)
        .border(1.0, k.c.border_base)
        .on_key(
            move |state: &mut AppState, event: &KeyEvent, _tx: &mut Tx| {
                if event.mods != rune::Mods::default() {
                    return false;
                }
                let (width_delta, height_delta) = match event.key {
                    Key::Left => (-2, 0),
                    Key::Right => (2, 0),
                    Key::Up => (0, -1),
                    Key::Down => (0, 1),
                    _ => return false,
                };
                resize_action(
                    state,
                    &keyboard_board,
                    &keyboard_snapshot,
                    &keyboard_id,
                    width_delta,
                    height_delta,
                );
                true
            },
        )
        .on_drag(
            move |state: &mut AppState, drag: &mut rune::Drag, _tx: &mut Tx| {
                if drag.phase != Phase::Up || drag.cancelled() {
                    return;
                }
                let width_delta = (drag.dx / RESIZE_UNIT).round() as i32 * 2;
                let height_delta = (drag.dy / RESIZE_UNIT).round() as i32;
                if width_delta != 0 || height_delta != 0 {
                    resize_action(state, &board, &snapshot, &id, width_delta, height_delta);
                }
            },
        )
        .child(typography::caption(k, "↘")),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::NativeDashboardWidgetSource;

    fn widget(id: &str, x: u32, y: u32, w: u32, h: u32) -> NativeDashboardWidgetIdentity {
        NativeDashboardWidgetIdentity {
            id: id.to_owned(),
            title: id.to_owned(),
            workflow_id: format!("workflow-{id}"),
            source: NativeDashboardWidgetSource::UnsupportedWidget,
            captured_run_id: None,
            layout: WidgetLayout { x, y, w, h },
        }
    }

    #[test]
    fn drag_order_and_resize_pack_without_overlap() {
        let widgets = vec![widget("a", 0, 0, 6, 4), widget("b", 6, 0, 6, 4)];
        let order = moved(&widgets, "b", -1).expect("move");
        assert_eq!(order[0].widget_id, "b");
        assert_eq!(
            order[0].layout,
            WidgetLayout {
                x: 0,
                y: 0,
                w: 6,
                h: 4
            }
        );
        assert_eq!(
            order[1].layout,
            WidgetLayout {
                x: 6,
                y: 0,
                w: 6,
                h: 4
            }
        );

        let resized = resized(&widgets, "a", 6, 2).expect("resize");
        assert_eq!(
            resized[0].layout,
            WidgetLayout {
                x: 0,
                y: 0,
                w: 12,
                h: 6
            }
        );
        assert_eq!(
            resized[1].layout,
            WidgetLayout {
                x: 0,
                y: 6,
                w: 6,
                h: 4
            }
        );
    }

    #[test]
    fn wide_widget_rows_follow_saved_y_and_x() {
        let widgets = vec![
            widget("a", 0, 0, 6, 4),
            widget("b", 6, 0, 6, 4),
            widget("c", 0, 4, 12, 4),
            widget("d", 0, 8, 6, 4),
        ];
        assert_eq!(grid_rows(&widgets, 2), vec![vec![0, 1], vec![2], vec![3]]);
        assert_eq!(
            grid_rows(&widgets, 1),
            vec![vec![0], vec![1], vec![2], vec![3]]
        );
    }

    #[test]
    fn wide_rows_follow_saved_y_and_x_not_input_order() {
        let widgets = vec![
            widget("later", 0, 4, 6, 4),
            widget("right", 6, 0, 6, 4),
            widget("left", 0, 0, 6, 4),
        ];
        assert_eq!(grid_rows(&widgets, 2), vec![vec![2, 1], vec![0]]);
    }

    #[test]
    fn saved_width_uses_twelve_column_geometry_and_narrow_mode_stacks() {
        let six = widget("six", 0, 0, 6, 4);
        let eight = widget("eight", 0, 0, 8, 5);
        let full = widget("full", 0, 0, 12, 4);
        assert_eq!(width_points(1200.0, &six, 2, 12.0), 594.0);
        assert_eq!(width_points(1200.0, &eight, 2, 12.0), 796.0);
        assert_eq!(width_points(1200.0, &full, 2, 12.0), 1200.0);
        assert_eq!(width_points(1200.0, &six, 1, 12.0), 1200.0);
    }
}
