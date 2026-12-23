import { expect, browser, $ } from '@wdio/globals';
import { closeExtraWindows } from '../helpers.js';
import {
  E2E_DASHBOARD_PREFIX,
  assertDashboardDarkTheme,
  cleanupDashboard,
  createEmptyDashboard,
  getSeededConnectionId,
  invokeBackend,
  openDashboardFromMain,
  seedSqlWidget,
} from '../helpers/data-dashboard.js';

const DASHBOARD_ID = `${E2E_DASHBOARD_PREFIX}-layout`;

interface Layout {
  x: number;
  y: number;
  w: number;
  h: number;
}

interface LayoutWidget {
  id: string;
  layout: Layout;
}

interface LayoutDashboard {
  id: string;
  widgets: LayoutWidget[];
  [key: string]: unknown;
}

describe('数据看板布局持久化', () => {
  let mainWindow: string;
  let firstWidgetId = '';
  let secondWidgetId = '';

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    await assertDashboardDarkTheme();
    await cleanupDashboard(DASHBOARD_ID);
    await createEmptyDashboard(DASHBOARD_ID, 'E2E Layout Board');
    const connectionId = await getSeededConnectionId();
    const first = await seedSqlWidget(DASHBOARD_ID, connectionId, {
      title: 'Layout First',
      sql: 'SELECT 1 AS value',
    });
    const second = await seedSqlWidget(DASHBOARD_ID, connectionId, {
      title: 'Layout Second',
      sql: 'SELECT 2 AS value',
    });
    firstWidgetId = first.widget.id;
    secondWidgetId = second.widget.id;

    const dashboard = await invokeBackend<LayoutDashboard>('get_dashboard', { id: DASHBOARD_ID });
    const widgets = dashboard.widgets.map((widget, index) => ({
      ...widget,
      layout: { x: index * 6, y: 0, w: 6, h: 4 },
    }));
    await invokeBackend('save_dashboard', { dashboard: { ...dashboard, widgets } });
  });

  after(async () => {
    try {
      await browser.switchToWindow(mainWindow);
      await cleanupDashboard(DASHBOARD_ID);
    } catch {
      /* The app may have closed after a failed startup. */
    }
    await closeExtraWindows(mainWindow);
  });

  it('reorders by drag, resizes by keyboard, and restores the saved grid', async () => {
    await openDashboardFromMain(mainWindow, DASHBOARD_ID);
    await browser.waitUntil(
      async () =>
        browser.execute(
          () => document.querySelectorAll('[data-testid^="dashboard-layout-item-"]').length === 2,
        ),
      { timeout: 10000, interval: 200, timeoutMsg: 'two dashboard items did not render' },
    );

    await browser.execute(
      (sourceId: string, targetId: string) => {
        const source = document.querySelector<HTMLElement>(
          `[data-widget-id="${sourceId}"] [data-testid="dashboard-tile-drag-handle"]`,
        );
        const target = document.querySelector<HTMLElement>(
          `[data-testid="dashboard-layout-item-${targetId}"]`,
        );
        if (!source || !target) throw new Error('dashboard drag source or target is missing');
        const dataTransfer = new DataTransfer();
        source.dispatchEvent(
          new DragEvent('dragstart', { bubbles: true, cancelable: true, dataTransfer }),
        );
        target.dispatchEvent(
          new DragEvent('dragover', { bubbles: true, cancelable: true, dataTransfer }),
        );
        target.dispatchEvent(
          new DragEvent('drop', { bubbles: true, cancelable: true, dataTransfer }),
        );
        source.dispatchEvent(
          new DragEvent('dragend', { bubbles: true, cancelable: true, dataTransfer }),
        );
      },
      firstWidgetId,
      secondWidgetId,
    );

    await browser.waitUntil(
      async () => {
        const dashboard = await invokeBackend<LayoutDashboard>('get_dashboard', {
          id: DASHBOARD_ID,
        });
        const first = dashboard.widgets.find((widget) => widget.id === firstWidgetId);
        const second = dashboard.widgets.find((widget) => widget.id === secondWidgetId);
        return first?.layout.x === 6 && second?.layout.x === 0;
      },
      { timeout: 10000, interval: 200, timeoutMsg: 'drag order was not saved to the dashboard' },
    );

    const resize = await $(
      `[data-widget-id="${secondWidgetId}"] [data-testid="dashboard-tile-resize"]`,
    );
    await resize.click();
    await browser.keys('ArrowRight');
    await browser.waitUntil(
      async () => {
        const dashboard = await invokeBackend<LayoutDashboard>('get_dashboard', {
          id: DASHBOARD_ID,
        });
        return dashboard.widgets.find((widget) => widget.id === secondWidgetId)?.layout.w === 8;
      },
      { timeout: 10000, interval: 200, timeoutMsg: 'keyboard width adjustment was not saved' },
    );
    await browser.keys('ArrowDown');
    await browser.waitUntil(
      async () => {
        const dashboard = await invokeBackend<LayoutDashboard>('get_dashboard', {
          id: DASHBOARD_ID,
        });
        const second = dashboard.widgets.find((widget) => widget.id === secondWidgetId);
        return second?.layout.w === 8 && second.layout.h === 5;
      },
      { timeout: 10000, interval: 200, timeoutMsg: 'resize was not saved to the dashboard' },
    );

    await $('[data-testid="workspace-nav-workflow"]').click();
    await $('[data-testid="workflow-workspace"]').waitForDisplayed({ timeout: 10000 });
    await openDashboardFromMain(mainWindow, DASHBOARD_ID);
    const restored = await browser.execute((widgetId: string) => {
      const item = document.querySelector<HTMLElement>(
        `[data-testid="dashboard-layout-item-${widgetId}"]`,
      );
      const row = item?.parentElement;
      return item && row
        ? {
            gridColumn: item.style.gridColumn,
            minHeight: item.style.minHeight,
            wide: row.style.gridTemplateColumns.startsWith('repeat(12,'),
          }
        : null;
    }, secondWidgetId);
    if (!restored) throw new Error('the restored dashboard item did not render');
    expect(restored.gridColumn).toBe(restored.wide ? '1 / span 8' : '1 / span 1');
    expect(restored.minHeight).toBe('400px');

    const persisted = await invokeBackend<LayoutDashboard>('get_dashboard', { id: DASHBOARD_ID });
    expect(persisted.widgets.find((widget) => widget.id === firstWidgetId)?.layout).toEqual({
      x: 0,
      y: 5,
      w: 6,
      h: 4,
    });
    expect(persisted.widgets.find((widget) => widget.id === secondWidgetId)?.layout).toEqual({
      x: 0,
      y: 0,
      w: 8,
      h: 5,
    });
  });
});
