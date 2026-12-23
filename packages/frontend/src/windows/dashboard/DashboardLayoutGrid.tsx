import { useEffect, useRef, useState, type ReactNode } from 'react';
import type { DashboardWidget } from '../../types/dashboard';
import { DASHBOARD_LAYOUT_WIDE_MIN_WIDTH } from './layout';

const WIDGET_DRAG_TYPE = 'application/x-datazen-dashboard-widget';
const ROW_UNIT_PX = 80;
const MIN_WIDGET_HEIGHT_PX = 320;

export interface DashboardLayoutGridProps {
  widgets: DashboardWidget[];
  onMove: (widgetId: string, targetId: string) => void;
  renderWidget: (widget: DashboardWidget, index: number) => ReactNode;
  addWidget: ReactNode;
}

export function DashboardLayoutGrid({
  widgets,
  onMove,
  renderWidget,
  addWidget,
}: Readonly<DashboardLayoutGridProps>) {
  const gridRef = useRef<HTMLDivElement>(null);
  const [wide, setWide] = useState(false);

  useEffect(() => {
    const grid = gridRef.current;
    if (!grid || typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(([entry]) => {
      if (entry) setWide(entry.contentRect.width >= DASHBOARD_LAYOUT_WIDE_MIN_WIDTH);
    });
    observer.observe(grid);
    return () => observer.disconnect();
  }, []);

  const rows = (() => {
    if (widgets.length === 0) return [];
    if (!wide) return [widgets.map((widget, index) => ({ widget, index }))];
    const grouped = new Map<number, Array<{ widget: DashboardWidget; index: number }>>();
    widgets.forEach((widget, index) => {
      const row = grouped.get(widget.layout.y) ?? [];
      row.push({ widget, index });
      grouped.set(widget.layout.y, row);
    });
    return [...grouped.entries()]
      .sort(([left], [right]) => left - right)
      .map(([, row]) =>
        row.sort(
          (left, right) => left.widget.layout.x - right.widget.layout.x || left.index - right.index,
        ),
      );
  })();

  return (
    <div ref={gridRef} className="flex min-w-0 flex-col gap-3" data-testid="dashboard-grid">
      {rows.map((row) => (
        <div
          key={`dashboard-layout-row-${row[0]?.widget.layout.y ?? 0}`}
          className="grid min-w-0 gap-3"
          data-dashboard-layout-row={row[0]?.widget.layout.y ?? 0}
          style={{ gridTemplateColumns: `repeat(${wide ? 12 : 1}, minmax(0, 1fr))` }}
        >
          {row.map(({ widget, index }) => {
            const span = wide ? Math.min(12, Math.max(3, widget.layout.w)) : 1;
            const column = Math.min(12 - span + 1, Math.max(1, widget.layout.x + 1));
            return (
              <div
                key={widget.id}
                data-dashboard-widget={widget.id}
                data-testid={`dashboard-layout-item-${widget.id}`}
                className="min-w-0"
                style={{
                  gridColumn: wide ? `${column} / span ${span}` : '1 / span 1',
                  minHeight: `${Math.max(MIN_WIDGET_HEIGHT_PX, widget.layout.h * ROW_UNIT_PX)}px`,
                }}
                onDragOver={(event) => {
                  if (event.dataTransfer.types.includes(WIDGET_DRAG_TYPE)) event.preventDefault();
                }}
                onDrop={(event) => {
                  const widgetId = event.dataTransfer.getData(WIDGET_DRAG_TYPE);
                  if (!widgetId || widgetId === widget.id) return;
                  event.preventDefault();
                  onMove(widgetId, widget.id);
                }}
              >
                {renderWidget(widget, index)}
              </div>
            );
          })}
        </div>
      ))}
      <div className="w-full">{addWidget}</div>
    </div>
  );
}
