import { expect, browser, $ } from '@wdio/globals';
import { closeExtraWindows } from '../helpers.js';
import {
  E2E_DASHBOARD_PREFIX,
  assertDashboardDarkTheme,
  cleanupDashboard,
  createEmptyDashboard,
  invokeBackend,
  openDashboardFromMain,
  openSettingsWindow,
} from '../helpers/data-dashboard.js';

const DASHBOARD_ID = `${E2E_DASHBOARD_PREFIX}-entry`;

describe('数据看板入口 (UJ-01, UJ-11)', () => {
  let mainWindow: string;

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    await browser.pause(1000);
    await assertDashboardDarkTheme();
    expect(await invokeBackend<{ id: string }[]>('list_dashboards')).toEqual([]);
    await openDashboardFromMain(mainWindow);
    await $('[data-testid="dashboard-empty-boards"]').waitForDisplayed({ timeout: 10000 });
    await expect(await $('[data-testid="dashboard-create-first"]')).toBeDisplayed();
    await cleanupDashboard(DASHBOARD_ID);
    await createEmptyDashboard(DASHBOARD_ID, 'E2E Entry Board');
    await $('[data-testid="workspace-nav-workflow"]').click();
    await $('[data-testid="workflow-workspace"]').waitForDisplayed({ timeout: 10000 });
  });

  after(async () => {
    try {
      await browser.switchToWindow(mainWindow);
      await cleanupDashboard(DASHBOARD_ID);
    } catch {
      /* ok */
    }
    await closeExtraWindows(mainWindow);
  });

  it('UJ-01: 主窗口导航应打开嵌入看板面板（无 dashboard-dialog）', async () => {
    await openDashboardFromMain(mainWindow, DASHBOARD_ID);

    const dialog = await $('[data-testid="dashboard-dialog"]');
    expect(await dialog.isExisting()).toBe(false);

    const root = await $('[data-testid="dashboard-panel"]');
    await expect(root).toBeDisplayed();
    const selectedTab = await $(
      `[data-testid="dashboard-tab"][data-dashboard-id="${DASHBOARD_ID}"]`,
    );
    await selectedTab.waitForDisplayed({ timeout: 10000 });
    expect(await selectedTab.getAttribute('class')).toContain('font-medium');
    await expect(await $('[data-testid="dashboard-add-widget"]')).toBeDisplayed();
    expect(await $('[data-testid="dashboard-tile"]').isExisting()).toBe(false);

    await $('[data-testid="workspace-nav-workflow"]').click();
    await $('[data-testid="workflow-workspace"]').waitForDisplayed({ timeout: 10000 });
    await openDashboardFromMain(mainWindow, DASHBOARD_ID);
    const restoredTab = await $(
      `[data-testid="dashboard-tab"][data-dashboard-id="${DASHBOARD_ID}"]`,
    );
    await restoredTab.waitForDisplayed({ timeout: 10000 });
    expect(await restoredTab.getAttribute('class')).toContain('font-medium');
    await expect(await $('[data-testid="dashboard-add-widget"]')).toBeDisplayed();
    expect(await $('[data-testid="dashboard-tile"]').isExisting()).toBe(false);
  });

  it('UJ-11: 设置窗口不应包含监控/Monitor 分区', async () => {
    await openSettingsWindow();

    const monitorNav = await $('[data-testid="settings-nav-monitor"]');
    expect(await monitorNav.isExisting()).toBe(false);

    const body = await $('body').getText();
    expect(body.includes('监控') || body.includes('Monitor')).toBe(false);
  });
});
