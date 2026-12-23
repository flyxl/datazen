import { expect, browser, $ } from '@wdio/globals';
import {
  connectSeededPgInWorkspace,
  executeSQL,
  executeSQLChecked,
  invokeBackend,
  openConnectionsWorkspace,
  openQueryTab,
} from '../helpers.js';
import { closeWorkspacePanels } from '../lib/testDataLifecycle.js';
import { t } from '../i18n.js';

const HISTORY_MARKER = 'r24_dark_headless_20261222';
const HISTORY_SQL = [
  `SELECT '${HISTORY_MARKER}_alpha' AS marker`,
  `SELECT '${HISTORY_MARKER}_beta' AS marker`,
  `SELECT * FROM ${HISTORY_MARKER}_missing_relation`,
];

interface HistoryRow {
  id: string;
  sql: string;
  success: boolean;
  errorMessage: string | null;
}

interface HistoryPage {
  entries: HistoryRow[];
  total: number;
}

async function findFixtureHistory(): Promise<HistoryPage> {
  return invokeBackend<HistoryPage>('get_query_history_page', {
    limit: 200,
    connectionId: null,
    database: null,
    schema: null,
    search: HISTORY_MARKER,
    since: null,
    until: null,
    order: 'recent',
  });
}

async function openGlobalHistory(): Promise<void> {
  const opener = await $('[data-testid="view-all-history-button"]');
  await opener.waitForClickable({ timeout: 10000 });
  await opener.click();
  await $('[data-testid="global-query-history-dialog"]').waitForDisplayed({ timeout: 10000 });
}

describe('R24 global query history Dark (React/Tauri headless)', () => {
  let mainWindow = '';

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    await connectSeededPgInWorkspace();
    await openQueryTab();
    for (const sql of HISTORY_SQL.slice(0, 2)) await executeSQLChecked(sql);
    await executeSQL(HISTORY_SQL[2]);
    await closeWorkspacePanels(browser);
    await openConnectionsWorkspace(mainWindow);
    await $('[data-testid="connection-workspace-home"]').waitForDisplayed({ timeout: 10000 });
    await $('[data-testid="view-all-history-button"]').waitForClickable({ timeout: 10000 });
  });

  afterEach(async () => {
    const dialog = await $('[data-testid="global-query-history-dialog"]');
    if (await dialog.isExisting()) {
      if (await dialog.isDisplayed().catch(() => false)) {
        await browser.keys('Escape').catch(() => undefined);
      }
      await dialog.waitForDisplayed({ reverse: true, timeout: 5000 }).catch(() => undefined);
    }
  });

  after(async () => {
    await closeWorkspacePanels(browser).catch(() => undefined);
    const rows = await findFixtureHistory().catch(() => ({ entries: [], total: 0 }));
    for (const row of rows.entries) {
      await invokeBackend('delete_query_history', { id: row.id }).catch(() => undefined);
    }
  });

  it('opens the real home dialog in Dark at wide and narrow sizes, filters, cancels without writes and restores focus', async () => {
    const themeIsDark = await browser.execute(
      () =>
        document.documentElement.classList.contains('dark') ||
        document.body.classList.contains('dark'),
    );
    expect(themeIsDark).toBe(true);
    const seeded = await findFixtureHistory();
    expect(seeded.total).toBe(3);
    const failed = seeded.entries.find((entry) => !entry.success);
    expect(failed?.sql).toContain(`${HISTORY_MARKER}_missing_relation`);
    const failureMessage = failed?.errorMessage ?? '';
    expect(failureMessage.length).toBeGreaterThan(0);
    const alpha = seeded.entries.find((entry) => entry.sql.includes(`${HISTORY_MARKER}_alpha`));
    expect(alpha).toBeDefined();

    for (const size of [
      { width: 1440, height: 900 },
      { width: 960, height: 640 },
    ]) {
      await browser.setWindowSize(size.width, size.height);
      await openGlobalHistory();
      await browser.waitUntil(
        async () => (await $$('[data-testid="global-history-item"]')).length >= 3,
        {
          timeout: 10000,
          timeoutMsg: 'Global history did not show the success and failure fixtures',
        },
      );
      const failedRow = await $(
        `[data-testid="global-history-item"][data-history-id="${failed?.id}"]`,
      );
      expect(await failedRow.getText()).toContain(t('common.executionFailed'));
      expect(await failedRow.getText()).not.toContain(failureMessage);

      const search = await $('[data-testid="global-history-search"]');
      await search.setValue('AS marker');
      await browser.waitUntil(
        async () => (await $$('[data-testid="global-history-item"]')).length === 2,
        { timeout: 10000, timeoutMsg: 'Success-only search did not isolate two geometry fixtures' },
      );
      const toolbarOrder = await browser.execute(() =>
        [
          '[data-testid="global-history-select-all"]',
          '[data-testid="global-history-export"]',
          '[data-testid="global-history-clear"]',
        ].map((selector) => document.querySelector(selector)?.getAttribute('data-testid') ?? null),
      );
      expect(toolbarOrder).toEqual([
        'global-history-select-all',
        'global-history-export',
        'global-history-clear',
      ]);
      const rowActionOrder = await browser.execute((entryId: string) => {
        const row = [
          ...document.querySelectorAll<HTMLElement>('[data-testid="global-history-item"]'),
        ].find((item) => item.dataset.historyId === entryId);
        return [
          ...(row?.querySelectorAll<HTMLButtonElement>('button[data-history-action]') ?? []),
        ].map((button) => button.dataset.historyAction);
      }, alpha?.id ?? '');
      expect(rowActionOrder).toEqual(['copy', 'favorite', 'open', 'delete']);
      const geometry = await browser.execute(() => {
        const dialog = document.querySelector<HTMLElement>(
          '[data-testid="global-query-history-dialog"]',
        );
        const body = dialog?.querySelector<HTMLElement>('.max-h-\\[70vh\\]');
        const rect = dialog?.getBoundingClientRect();
        return rect && body
          ? {
              viewport: { width: window.innerWidth, height: window.innerHeight },
              dialog: {
                x: rect.x,
                y: rect.y,
                width: rect.width,
                height: rect.height,
              },
              body: {
                height: body.clientHeight,
                scrollHeight: body.scrollHeight,
              },
            }
          : null;
      });
      expect(geometry).not.toBeNull();
      expect(geometry?.dialog.width ?? 0).toBeGreaterThan(600);
      expect(geometry?.dialog.x ?? -1).toBeGreaterThanOrEqual(15);
      expect((geometry?.dialog.x ?? 0) + (geometry?.dialog.width ?? 0)).toBeLessThanOrEqual(
        size.width - 15,
      );
      expect((geometry?.dialog.y ?? 0) + (geometry?.dialog.height ?? 0)).toBeLessThanOrEqual(
        size.height - 15,
      );
      console.log(`[R24 Dark] ${size.width}x${size.height}: ${JSON.stringify(geometry)}`);

      await search.setValue(`${HISTORY_MARKER}_alpha`);
      await browser.waitUntil(
        async () => (await $$('[data-testid="global-history-item"]').length) === 1,
        {
          timeout: 10000,
          timeoutMsg: 'Global history did not narrow to the matching seeded SQL',
        },
      );
      const visibleText = await $('[data-testid="global-history-item"]').getText();
      expect(visibleText).toContain(`${HISTORY_MARKER}_alpha`);
      expect(visibleText).not.toContain(`${HISTORY_MARKER}_beta`);

      await search.setValue(HISTORY_MARKER);
      await browser.waitUntil(
        async () => (await $$('[data-testid="global-history-item"]').length) === 3,
        {
          timeout: 10000,
          timeoutMsg: 'Clearing history search did not restore the seeded history rows',
        },
      );
      await $('[data-testid="global-history-clear"]').click();
      const cancelClear = await $(`button*=${t('query.historyCancel')}`);
      await cancelClear.waitForDisplayed({ timeout: 5000 });
      await cancelClear.click();
      await browser.waitUntil(
        async () =>
          browser.execute(
            () =>
              document.activeElement ===
              document.querySelector('[data-testid="global-history-search"]'),
          ),
        { timeout: 3000, timeoutMsg: 'Clear cancel did not return focus to history search' },
      );
      expect((await findFixtureHistory()).total).toBe(3);

      await browser.keys('Escape');
      await browser.waitUntil(
        async () => !(await $('[data-testid="global-query-history-dialog"]').isExisting()),
        { timeout: 5000, timeoutMsg: 'Escape did not close Global Query History' },
      );
      const focusTestId = await browser.execute(() =>
        document.activeElement?.getAttribute('data-testid'),
      );
      expect(focusTestId).toBe('view-all-history-button');
    }
  });

  it('removes a deleted history row from the visible page immediately', async () => {
    await browser.setWindowSize(1440, 900);
    await openGlobalHistory();
    const search = await $('[data-testid="global-history-search"]');
    await search.setValue(`${HISTORY_MARKER}_alpha`);

    await browser.waitUntil(
      async () => {
        const rows = await $$('[data-testid="global-history-item"]');
        return rows.length === 1 && (await rows[0].getText()).includes(`${HISTORY_MARKER}_alpha`);
      },
      { timeout: 10000, timeoutMsg: 'Search did not isolate the alpha history row' },
    );
    const row = await $('[data-testid="global-history-item"]');
    await row.waitForDisplayed({ timeout: 10000 });
    await row.$('button[data-history-action="delete"]').click();
    await browser.waitUntil(
      async () => (await $$('[data-testid="global-history-item"]').length) === 0,
      {
        timeout: 5000,
        timeoutMsg: 'Deleting a query history row left a stale card in the dialog',
      },
    );

    expect((await findFixtureHistory()).total).toBe(2);

    await search.setValue(HISTORY_MARKER);
    await browser.waitUntil(
      async () => (await $$('[data-testid="global-history-item"]')).length === 2,
      { timeout: 10000, timeoutMsg: 'Reset did not restore remaining marker history' },
    );
    await $('[data-testid="global-history-clear"]').click();
    const confirm = await $(`button*=${t('query.historyConfirm')}`);
    await confirm.waitForClickable({ timeout: 5000 });
    await confirm.click();

    await browser.waitUntil(
      async () => (await $$('[data-testid="global-history-item"]')).length === 0,
      { timeout: 5000, timeoutMsg: 'Confirmed clear left query history rows visible' },
    );
    expect((await findFixtureHistory()).total).toBe(0);
    await $('[data-testid="global-query-history-dialog"]').waitForDisplayed();
  });
});
