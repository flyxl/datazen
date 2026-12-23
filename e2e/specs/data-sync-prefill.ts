import { expect, browser, $ } from '@wdio/globals';
import { seedSecondPgConnection } from '../lib/testDataLifecycle.js';
import {
  clickCardConnectButton,
  clickTableInSidebar,
  closeExtraWindows,
  connectSeededPgInWorkspace,
  E2E_PG_CONNECTION_ID,
  E2E_PG_CONN_NAME,
  expandConnectedConnectionInNavigator,
  invokeBackend,
  switchToNewWindow,
} from '../helpers.js';

describe('数据同步子窗预填', () => {
  it('数据同步从 A/B 打开时只在关闭旧子窗后更新源范围', async () => {
    const mainWindow = await browser.getWindowHandle();
    const source = E2E_PG_CONNECTION_ID;
    const profiles =
      await invokeBackend<Array<{ id: string; database?: string }>>('get_connections');
    const database = profiles.find(({ id }) => id === source)?.database;
    if (!database) throw new Error('The isolated PostgreSQL profile must name a database');
    const databaseB = 'datazen_sync_tgt';
    expect(databaseB).not.toBe(database);
    await seedSecondPgConnection(browser, databaseB);
    await browser.url('tauri://localhost');
    await connectSeededPgInWorkspace();
    await clickCardConnectButton('E2E-PG-目标');
    await expandConnectedConnectionInNavigator('E2E-PG-目标');
    await clickTableInSidebar('product');
    const hostSettings = await invokeBackend<Record<string, unknown>>('get_host_settings');
    await invokeBackend('save_host_settings', {
      settings: { ...hostSettings, language: 'en' },
    });
    await browser.pause(350);
    const selected = () =>
      browser.execute(() =>
        document
          .querySelector('[data-testid="panel-tab-select"][aria-selected="true"]')
          ?.getAttribute('aria-label'),
      );
    const mainTable = await selected();
    expect(mainTable).toContain('product');
    const checkMainTable = async () => {
      // Expanding another saved connection may activate its workspace. Return
      // to A without selecting the table again: the original panel must exist.
      if ((await selected()) !== mainTable) await clickCardConnectButton(E2E_PG_CONN_NAME);
      await browser.waitUntil(async () => (await selected()) === mainTable, {
        timeoutMsg: 'The original table tab did not survive the Data Sync child',
      });
    };
    const openFrom = async (name: string) => {
      await expandConnectedConnectionInNavigator(
        name === database ? E2E_PG_CONN_NAME : 'E2E-PG-目标',
      );
      const row = `[data-tree-node="db"][data-db-name="${name}"]`;
      await $(row).waitForExist({ timeout: 10000 });
      await browser.execute((selector) => {
        const element = document.querySelector(selector);
        if (!element) throw new Error('Missing database row');
        const { left, top, width, height } = element.getBoundingClientRect();
        element.dispatchEvent(
          new MouseEvent('contextmenu', {
            bubbles: true,
            cancelable: true,
            clientX: left + width / 2,
            clientY: top + height / 2,
          }),
        );
      }, row);
      await $('[data-testid="web-context-item-compare-data"]').click();
    };
    const getScope = async (expectedDatabase: string) => {
      await $('[data-testid="data-sync-window"]').waitForDisplayed();
      await browser.waitUntil(async () =>
        (await $('[data-testid="data-sync-source-database"]').getText()).includes(expectedDatabase),
      );
      return browser.execute(() => {
        const params = new URLSearchParams(location.search);
        const target = document.querySelector('[data-testid="data-sync-target"] button');
        return {
          source: params.get('sourceId'),
          database: params.get('sourceDatabase'),
          schema: params.get('sourceSchema'),
          target: params.get('targetId'),
          targetSelected: target?.textContent?.includes('PostgreSQL') ?? false,
        };
      });
    };
    const scopeA = {
      source,
      database,
      schema: null,
      target: null,
      targetSelected: false,
    };
    const closeChild = async (handle: string) => {
      await browser.switchToWindow(handle);
      await browser.closeWindow();
      await browser.waitUntil(async () => !(await browser.getWindowHandles()).includes(handle), {
        timeout: 5000,
        timeoutMsg: 'The existing Data Sync child did not close',
      });
      await browser.switchToWindow(mainWindow);
    };
    try {
      await openFrom(database);
      const child = await switchToNewWindow(mainWindow);
      expect(await getScope(database)).toEqual(scopeA);

      // Compare the real Tauri WebView's page geometry with the Native Rune
      // 1000x700 endpoint tree. The app is in quiet mode during E2E, so this
      // resizes only the hidden child window and does not take desktop focus.
      await browser.setWindowSize(1000, 700);
      await browser.waitUntil(
        () => browser.execute(() => innerWidth === 1000 && innerHeight === 700),
        { timeoutMsg: 'Data Sync child did not reach the parity viewport' },
      );
      const sourceSchema = $('[data-testid="data-sync-source-schema"]');
      await sourceSchema.waitForDisplayed({ timeout: 10000 });
      expect(await sourceSchema.getText()).toContain('public');
      const layout = await browser.execute(() => {
        const root = document.querySelector<HTMLElement>('[data-testid="data-sync-window"]');
        const rect = (element: Element | null): number[] | null => {
          if (!element) return null;
          const value = element.getBoundingClientRect();
          return [value.x, value.y, value.width, value.height];
        };
        const byTestId = (id: string) => document.querySelector(`[data-testid="${id}"]`);
        const endpointStep = byTestId('data-sync-step-endpoints');
        const stepper = endpointStep?.closest('div.border-b') ?? null;
        const titlebar = root?.firstElementChild ?? null;
        const stepperRect = stepper?.getBoundingClientRect();
        const titlebarRect = titlebar?.getBoundingClientRect();
        const content = stepper?.nextElementSibling ?? null;
        const navigation = content?.nextElementSibling ?? null;
        const statusbar = navigation?.nextElementSibling ?? null;
        return {
          viewport: [innerWidth, innerHeight],
          root: rect(root),
          titlebar: rect(titlebar),
          stepper: rect(stepper),
          content: rect(content),
          navigation: rect(navigation),
          statusbar: rect(statusbar),
          statusOffset: stepperRect && titlebarRect ? stepperRect.top - titlebarRect.bottom : null,
          profile: rect(byTestId('data-sync-profile-controls')),
          profileName: rect(byTestId('data-sync-profile-name')),
          source: rect(byTestId('data-sync-source')),
          sourceDatabase: rect(byTestId('data-sync-source-database')),
          sourceSchema: rect(byTestId('data-sync-source-schema')),
          targetSchema: rect(byTestId('data-sync-target-schema')),
          target: rect(byTestId('data-sync-target')),
          targetDatabase: rect(byTestId('data-sync-target-database')),
          back: rect(byTestId('data-sync-back')),
          next: rect(byTestId('data-sync-next')),
        };
      });
      const assertRect = (
        name: string,
        actual: number[] | null,
        expected: number[],
        tolerance = 1,
      ) => {
        if (
          !actual ||
          actual.length !== expected.length ||
          actual.some((value, index) => Math.abs(value - expected[index]) > tolerance)
        ) {
          throw new Error(`${name} geometry differs from Native Rune: ${JSON.stringify(actual)}`);
        }
      };
      expect(layout.viewport).toEqual([1000, 700]);
      assertRect('root', layout.root, [0, 0, 1000, 700]);
      assertRect('titlebar', layout.titlebar, [0, 0, 1000, 40]);
      const statusOffset = layout.statusOffset ?? 0;
      expect(statusOffset).toBeGreaterThanOrEqual(0);
      assertRect('stepper', layout.stepper, [0, 40 + statusOffset, 1000, 49]);
      assertRect('content', layout.content, [0, 89 + statusOffset, 1000, 510 - statusOffset]);
      assertRect('navigation', layout.navigation, [0, 599, 1000, 61]);
      assertRect('statusbar', layout.statusbar, [0, 660, 1000, 40]);
      assertRect('profile', layout.profile, [188, 113 + statusOffset, 624, 118]);
      assertRect('profile name', layout.profileName, [201, 150 + statusOffset, 208, 32]);
      assertRect('source', layout.source, [213, 272 + statusOffset, 275, 163]);
      assertRect('source database', layout.sourceDatabase, [213, 336 + statusOffset, 275, 36]);
      assertRect('source schema', layout.sourceSchema, [213, 380 + statusOffset, 275, 55]);
      assertRect('target', layout.target, [512, 272 + statusOffset, 275, 100]);
      assertRect('target database', layout.targetDatabase, [512, 336 + statusOffset, 275, 36]);
      expect(layout.targetSchema).toBeNull();
      assertRect('back button', layout.back, [24, 612, layout.back?.[2] ?? 0, 36], 5);
      assertRect(
        'next button',
        layout.next,
        [976 - (layout.next?.[2] ?? 0), 612, layout.next?.[2] ?? 0, 36],
        5,
      );

      await browser.switchToWindow(mainWindow);
      await openFrom(databaseB);
      await $('[data-testid="web-context-menu"]').waitForExist({ reverse: true, timeout: 5000 });
      expect((await browser.getWindowHandles()).sort()).toEqual([mainWindow, child].sort());
      await browser.switchToWindow(child);
      expect(await getScope(database)).toEqual(scopeA);

      await closeChild(child);
      expect(await browser.getWindowHandles()).toEqual([mainWindow]);
      await checkMainTable();
      await openFrom(databaseB);
      const reopened = await switchToNewWindow(mainWindow);
      expect(await getScope(databaseB)).toEqual({
        ...scopeA,
        source: 'conn_e2e_pg_tgt',
        database: databaseB,
      });
      await closeChild(reopened);
    } finally {
      await closeExtraWindows(mainWindow);
    }
    await checkMainTable();
  });
});
