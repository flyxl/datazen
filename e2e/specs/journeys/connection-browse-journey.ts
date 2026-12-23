/** Connect to an existing connection and browse its user-visible workspace. */
import { expect, browser, $ } from '@wdio/globals';
import { t } from '../../i18n.js';
import {
  captureJourneyStep,
  clickTableInSidebar,
  closeExtraWindows,
  connectSeededPgInWorkspace,
  openConnectionsWorkspace,
  switchSubTab,
  waitForSchemaTreeLoaded,
} from '../../helpers.js';

describe('查看连接完整用户旅程 (CONNECTION-BROWSE-JOURNEY)', () => {
  let mainWindow: string;

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    await openConnectionsWorkspace(mainWindow);
  });

  after(async () => {
    await closeExtraWindows(mainWindow);
  });

  it('完整旅程：连接列表 → 连接首页 → Schema 树 → 表数据 → 结构 → 返回数据', async () => {
    const disconnectedHome = await $('[data-testid="connection-workspace-home"]');
    await disconnectedHome.waitForDisplayed({ timeout: 10000 });
    expect(await disconnectedHome.getText()).toContain(t('connWin.home.selectConnectionTitle'));
    await captureJourneyStep('connection-browse-list-home');

    await connectSeededPgInWorkspace();
    const connectedHome = await $('[data-testid="connection-workspace-home"]');
    await connectedHome.waitForDisplayed({ timeout: 15000 });
    expect(await connectedHome.getText()).toContain('本地 PostgreSQL');
    expect(await connectedHome.getText()).toContain(t('connWin.home.status.connected'));
    await expect(await $('[data-testid="home-quick-new-query"]')).toBeDisplayed();
    await captureJourneyStep('connection-browse-connected-home');

    await waitForSchemaTreeLoaded();
    const tableName = 'product';
    await clickTableInSidebar(tableName);
    const dataTab = await $('[data-testid="sub-tab-data"]');
    await dataTab.waitForDisplayed({ timeout: 15000 });
    await expect(dataTab).toBeDisplayed();
    await captureJourneyStep('connection-browse-table-data');

    const homeButton = await $('[data-testid="panel-home"]');
    await homeButton.waitForDisplayed({ timeout: 10000 });
    await homeButton.click();
    await expect(await homeButton.getAttribute('aria-pressed')).toBe('true');

    const recentPanels = await $('[data-testid="recent-panels-section"]');
    await recentPanels.waitForDisplayed({ timeout: 10000 });
    await expect(await recentPanels.getText()).toContain(tableName);
    const recentPanel = await $('[data-testid="home-recent-panel"]');
    await expect(await recentPanel.getText()).toContain(tableName);
    await recentPanel.click();
    await expect(await homeButton.getAttribute('aria-pressed')).toBe('false');
    const reopenedTab = await $('[data-testid="panel-tab-select"][aria-selected="true"]');
    await expect(await reopenedTab.getText()).toContain(tableName);
    const reopenedDataTab = await $('[data-testid="sub-tab-data"]');
    await reopenedDataTab.waitForDisplayed({ timeout: 15000 });
    await expect(reopenedDataTab).toBeDisplayed();
    await captureJourneyStep('connection-browse-return-home-reopen-recent-panel');

    await switchSubTab('structure');
    await expect(await $('[data-testid="sub-tab-structure"]')).toBeDisplayed();
    await captureJourneyStep('connection-browse-structure');

    await switchSubTab('data');
    await captureJourneyStep('connection-browse-return-data');
  });
});
