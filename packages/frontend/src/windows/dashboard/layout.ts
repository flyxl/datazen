import type { DashboardWidget } from '../../types/dashboard';

export const DASHBOARD_LAYOUT_COLUMNS = 12;
export const DASHBOARD_LAYOUT_WIDE_MIN_WIDTH = 852;
const MIN_WIDGET_WIDTH = 3;
const MIN_WIDGET_HEIGHT = 2;
const MAX_WIDGET_HEIGHT = 12;

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

/** Repack widget rectangles in display order without overlap. */
export function packDashboardWidgets(widgets: DashboardWidget[]): DashboardWidget[] {
  let x = 0;
  let y = 0;
  let rowHeight = 0;

  return widgets.map((widget) => {
    const w = clamp(widget.layout.w, MIN_WIDGET_WIDTH, DASHBOARD_LAYOUT_COLUMNS);
    const h = clamp(widget.layout.h, MIN_WIDGET_HEIGHT, MAX_WIDGET_HEIGHT);
    if (x + w > DASHBOARD_LAYOUT_COLUMNS) {
      y += rowHeight;
      x = 0;
      rowHeight = 0;
    }

    const packed = { ...widget, layout: { x, y, w, h } };
    x += w;
    rowHeight = Math.max(rowHeight, h);
    if (x === DASHBOARD_LAYOUT_COLUMNS) {
      y += rowHeight;
      x = 0;
      rowHeight = 0;
    }
    return packed;
  });
}

export function moveDashboardWidget(
  widgets: DashboardWidget[],
  widgetId: string,
  targetId: string,
): DashboardWidget[] {
  const from = widgets.findIndex((widget) => widget.id === widgetId);
  const to = widgets.findIndex((widget) => widget.id === targetId);
  if (from < 0 || to < 0 || from === to) return widgets;

  const next = [...widgets];
  const [moved] = next.splice(from, 1);
  if (!moved) return widgets;
  next.splice(to, 0, moved);
  return packDashboardWidgets(next);
}

export function moveDashboardWidgetBy(
  widgets: DashboardWidget[],
  widgetId: string,
  offset: number,
): DashboardWidget[] {
  const from = widgets.findIndex((widget) => widget.id === widgetId);
  if (from < 0) return widgets;
  const to = clamp(from + offset, 0, widgets.length - 1);
  const target = widgets[to];
  return target ? moveDashboardWidget(widgets, widgetId, target.id) : widgets;
}

export function resizeDashboardWidget(
  widgets: DashboardWidget[],
  widgetId: string,
  widthDelta: number,
  heightDelta: number,
): DashboardWidget[] {
  if (!widgets.some((widget) => widget.id === widgetId)) return widgets;
  const resized = widgets.map((widget) =>
    widget.id === widgetId
      ? {
          ...widget,
          layout: {
            ...widget.layout,
            w: clamp(widget.layout.w + widthDelta, MIN_WIDGET_WIDTH, DASHBOARD_LAYOUT_COLUMNS),
            h: clamp(widget.layout.h + heightDelta, MIN_WIDGET_HEIGHT, MAX_WIDGET_HEIGHT),
          },
        }
      : widget,
  );
  return packDashboardWidgets(resized);
}
