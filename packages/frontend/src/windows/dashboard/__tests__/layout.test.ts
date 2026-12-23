import { describe, expect, it } from 'vitest';
import type { DashboardWidget } from '../../../types/dashboard';
import {
  moveDashboardWidget,
  moveDashboardWidgetBy,
  packDashboardWidgets,
  resizeDashboardWidget,
} from '../layout';

function widget(id: string, x = 0, y = 0, w = 6, h = 4): DashboardWidget {
  return {
    id,
    title: id,
    workflowId: `workflow-${id}`,
    viewMode: 'chart',
    layout: { x, y, w, h },
    refresh: { mode: 'manual' },
    enabled: true,
  };
}

describe('dashboard widget layout', () => {
  it('reorders by pointer target and repacks into non-overlapping grid slots', () => {
    const result = moveDashboardWidget([widget('a'), widget('b'), widget('c')], 'c', 'a');

    expect(result.map((entry) => entry.id)).toEqual(['c', 'a', 'b']);
    expect(result.map((entry) => entry.layout)).toEqual([
      { x: 0, y: 0, w: 6, h: 4 },
      { x: 6, y: 0, w: 6, h: 4 },
      { x: 0, y: 4, w: 6, h: 4 },
    ]);
  });

  it('uses keyboard move and resize changes with bounded dimensions', () => {
    const moved = moveDashboardWidgetBy([widget('a'), widget('b')], 'b', -1);
    const resized = resizeDashboardWidget(moved, 'b', 8, 50);

    expect(resized[0]?.id).toBe('b');
    expect(resized[0]?.layout).toEqual({ x: 0, y: 0, w: 12, h: 12 });
    expect(resized[1]?.layout).toEqual({ x: 0, y: 12, w: 6, h: 4 });
  });

  it('repacks pre-existing positions without changing card dimensions', () => {
    const result = packDashboardWidgets([
      widget('wide', 8, 20, 12, 6),
      widget('small', 4, 0, 6, 3),
    ]);

    expect(result.map((entry) => entry.layout)).toEqual([
      { x: 0, y: 0, w: 12, h: 6 },
      { x: 0, y: 6, w: 6, h: 3 },
    ]);
  });
});
