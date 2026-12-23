import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { createRequire } from 'node:module';
import { expect, browser, $ } from '@wdio/globals';
import {
  clickCardConnectButton,
  closeExtraWindows,
  executeSQLChecked,
  expandConnectedConnectionInNavigator,
  invokeBackend,
  openConnectionsWorkspace,
  openQueryTab,
  waitForConnectionToolbar,
} from '../helpers.js';

type SqliteFile = {
  exec(sql: string): void;
  close(): void;
};

type ClipboardCaptureWindow = Window & {
  __queryResultsCopiedText?: string;
};

const THEME_MODE: 'light' | 'dark' = process.env.E2E_THEME_MODE === 'dark' ? 'dark' : 'light';
const THEME_LABEL = THEME_MODE === 'dark' ? 'Dark' : 'Light';
const Sqlite = createRequire(import.meta.url)('better-sqlite3') as new (file: string) => SqliteFile;
const root = fs.mkdtempSync(path.join(os.tmpdir(), `datazen-query-results-${THEME_MODE}-parity-`));
const dbPath = path.join(root, 'query-results.sqlite');
const connectionId = `query_results_${THEME_MODE}_${Date.now().toString(36)}`;
const connectionName = `Query Results ${THEME_LABEL} ${Date.now().toString(36)}`;
const artifactDirectory = process.env.DATAZEN_QUERY_RESULTS_PARITY_DIR;

describe(`Query results ${THEME_LABEL} local parity`, () => {
  let mainWindow: string;
  let originalSettings: Record<string, unknown> | undefined;

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    originalSettings = await invokeBackend<Record<string, unknown>>('get_host_settings');
    const theme =
      typeof originalSettings.theme === 'object' && originalSettings.theme !== null
        ? (originalSettings.theme as Record<string, unknown>)
        : {};
    await invokeBackend('save_host_settings', {
      settings: {
        ...originalSettings,
        language: 'en',
        theme: { ...theme, mode: THEME_MODE, packId: null },
      },
    });

    const sqlite = new Sqlite(dbPath);
    try {
      sqlite.exec(
        'CREATE TABLE customers (id INTEGER PRIMARY KEY, customer_name TEXT NOT NULL); ' +
          "INSERT INTO customers VALUES (1, 'fixture-ada'), (2, 'fixture-lin'); " +
          'WITH RECURSIVE n(i) AS (VALUES (3) UNION ALL SELECT i + 1 FROM n WHERE i < 96) ' +
          "INSERT INTO customers SELECT i, 'auto-row-' || printf('%02d', i) FROM n",
      );
    } finally {
      sqlite.close();
    }

    await invokeBackend('save_connection', {
      config: {
        id: connectionId,
        name: connectionName,
        databaseType: 'sqlite',
        host: '',
        port: 0,
        username: '',
        password: '',
        database: dbPath,
        group: 'E2E',
        sslMode: 'disable',
        readOnly: true,
      },
    });
    await browser.execute(() => location.reload());
    await openConnectionsWorkspace();
    expect(await clickCardConnectButton(connectionName)).toBe(true);
    await waitForConnectionToolbar();
    await expandConnectedConnectionInNavigator(connectionName);
    await browser.execute(() => localStorage.removeItem('resize:query-editor-height'));
    await openQueryTab();
  });

  after(async () => {
    await closeExtraWindows(mainWindow).catch(() => {});
    await invokeBackend('delete_connection', { id: connectionId }).catch(() => undefined);
    if (originalSettings) {
      await invokeBackend('save_host_settings', { settings: originalSettings }).catch(
        () => undefined,
      );
    }
    await browser.execute(() => location.reload()).catch(() => undefined);
    fs.rmSync(root, { recursive: true, force: true });
  });

  it('sizes the automatic result pane to the active one-row and three-row result', async () => {
    const capture = async (rows: 1 | 3) => {
      await executeSQLChecked(
        `SELECT id, customer_name FROM customers WHERE id <= ${rows} ORDER BY id`,
      );
      await (
        await $('[data-testid="result-workspace-table"]')
      ).waitForDisplayed({ timeout: 10000 });
      await browser.waitUntil(
        async () =>
          browser.execute(
            (count: number) =>
              document.querySelectorAll(
                '[data-testid="result-workspace-table"] [data-testid="data-table-cell"]',
              ).length ===
              count * 2,
            rows,
          ),
        { timeout: 10000, timeoutMsg: `expected ${rows} active result rows` },
      );
      const snapshot = await browser.execute(() => {
        const rect = (selector: string) => {
          const element = document.querySelector(selector);
          if (!element) return null;
          const { x, y, width, height } = element.getBoundingClientRect();
          return [x, y, width, height].map((value) => Math.round(value * 100) / 100);
        };
        const cells = Array.from(
          document.querySelectorAll(
            '[data-testid="result-workspace-table"] [data-testid="data-table-cell"]',
          ),
        ).map((cell) => cell.textContent?.trim() ?? '');
        const headers = Array.from(
          document.querySelectorAll('[data-testid="result-workspace-table"] [data-col-header]'),
        ).map((header) => header.getAttribute('data-col-header') ?? '');
        const headerDetails = Array.from(
          document.querySelectorAll<HTMLElement>(
            '[data-testid="result-workspace-table"] [data-col-header]',
          ),
        ).map((header) => {
          const label = header.querySelector('[data-col-label]');
          return {
            name: header.getAttribute('data-col-header') ?? '',
            width: Math.round(header.getBoundingClientRect().width * 100) / 100,
            type: label?.children.item(1)?.textContent?.trim() ?? '',
          };
        });
        const results = rect('[data-testid="query-results-host"]');
        const firstCell = rect(
          '[data-testid="result-workspace-table"] [data-testid="data-table-cell"]',
        );
        return {
          viewport: { width: window.innerWidth, height: window.innerHeight },
          queryPanel: rect('[data-testid="query-panel"]'),
          editor: rect('[data-testid="query-editor-host"]'),
          results,
          resultTable: rect('[data-testid="result-workspace-table"]'),
          resultGrid: rect('[data-testid="result-grid-scroll"]'),
          headers,
          headerDetails,
          cells,
          firstCell,
          firstCellVisible:
            results !== null &&
            firstCell !== null &&
            firstCell[1] >= results[1] &&
            firstCell[1] + firstCell[3] <= results[1] + results[3],
        };
      });
      if (artifactDirectory) {
        fs.mkdirSync(artifactDirectory, { recursive: true });
        await browser.saveScreenshot(
          path.join(artifactDirectory, `react-result-${rows}-rows-960x720.png`),
        );
        fs.writeFileSync(
          path.join(artifactDirectory, `react-result-${rows}-rows-960x720.json`),
          `${JSON.stringify(snapshot, null, 2)}\n`,
        );
      }
      return snapshot;
    };

    const one = await capture(1);
    expect(one.viewport).toEqual({ width: 960, height: 720 });
    expect(one.headers).toEqual(['id', 'customer_name']);
    expect(one.headerDetails.map(({ name, type }) => ({ name, type }))).toEqual([
      { name: 'id', type: 'INTEGER' },
      { name: 'customer_name', type: 'TEXT' },
    ]);
    expect(one.headerDetails[0]?.width).toBeGreaterThanOrEqual(89);
    expect(one.headerDetails[0]?.width).toBeLessThanOrEqual(91);
    expect(one.headerDetails[1]?.width).toBeGreaterThanOrEqual(149);
    expect(one.headerDetails[1]?.width).toBeLessThanOrEqual(151);
    expect(one.cells).toEqual(['1', 'fixture-ada']);
    expect(one.firstCellVisible).toBe(true);
    const three = await capture(3);
    expect(three.cells).toEqual(['1', 'fixture-ada', '2', 'fixture-lin', '3', 'auto-row-03']);
    expect(three.firstCellVisible).toBe(true);
    expect(one.results?.[3]).toBe(220);
    expect(three.results?.[3]).toBe(246);
    expect(three.results?.[3] ?? 0).toBeGreaterThan(one.results?.[3] ?? 0);
  });

  it(`keeps 96 result rows scrollable and findable in a 960x640 ${THEME_LABEL} viewport`, async () => {
    const originalSize = await browser.getWindowSize();
    try {
      await browser.setWindowSize(960, 640);
      await browser.waitUntil(
        async () => browser.execute(() => window.innerWidth === 960 && window.innerHeight === 640),
        { timeout: 5000, timeoutMsg: 'React/Tauri did not reach the 960x640 viewport' },
      );
      await openQueryTab();
      await executeSQLChecked('SELECT id, customer_name FROM customers WHERE id <= 96 ORDER BY id');
      await (
        await $('[data-testid="result-workspace-table"]')
      ).waitForDisplayed({ timeout: 10000 });
      const initial = await browser.execute(() => {
        const rect = (selector: string) => {
          const element = document.querySelector(selector);
          if (!element) return null;
          const { x, y, width, height } = element.getBoundingClientRect();
          return [x, y, width, height].map((value) => Math.round(value * 100) / 100);
        };
        const result = rect('[data-testid="query-results-host"]');
        const firstCell = rect(
          '[data-testid="result-workspace-table"] [data-testid="data-table-cell"]',
        );
        const table = document.querySelector('[data-testid="result-workspace-table"]');
        const scrollTargets = table
          ? [table, ...Array.from(table.querySelectorAll('*'))].filter(
              (element): element is HTMLElement =>
                element instanceof HTMLElement &&
                ['auto', 'scroll'].includes(getComputedStyle(element).overflowY) &&
                element.scrollHeight > element.clientHeight + 1,
            )
          : [];
        const grid = scrollTargets.sort(
          (left, right) =>
            right.scrollHeight - right.clientHeight - (left.scrollHeight - left.clientHeight),
        )[0];
        return {
          viewport: { width: window.innerWidth, height: window.innerHeight },
          result,
          firstCell,
          scrollHeight: grid?.scrollHeight ?? 0,
          clientHeight: grid?.clientHeight ?? 0,
          scrollTargetCount: scrollTargets.length,
          firstCellVisible:
            result !== null &&
            firstCell !== null &&
            firstCell[1] >= result[1] &&
            firstCell[1] + firstCell[3] <= result[1] + result[3],
        };
      });
      expect(initial.viewport).toEqual({ width: 960, height: 640 });
      expect(initial.firstCellVisible).toBe(true);
      expect(initial.scrollHeight).toBeGreaterThan(initial.clientHeight);

      await browser.execute(() => {
        const table = document.querySelector('[data-testid="result-workspace-table"]');
        const scrollTargets = table
          ? [table, ...Array.from(table.querySelectorAll('*'))].filter(
              (element): element is HTMLElement =>
                element instanceof HTMLElement &&
                ['auto', 'scroll'].includes(getComputedStyle(element).overflowY) &&
                element.scrollHeight > element.clientHeight + 1,
            )
          : [];
        const grid = scrollTargets.sort(
          (left, right) =>
            right.scrollHeight - right.clientHeight - (left.scrollHeight - left.clientHeight),
        )[0];
        if (!grid) return;
        grid.scrollTop = grid.scrollHeight - grid.clientHeight;
        grid.dispatchEvent(new Event('scroll', { bubbles: true }));
        grid.dispatchEvent(new Event('scrollend', { bubbles: true }));
      });
      await browser.waitUntil(
        async () =>
          browser.execute(() =>
            Array.from(
              document.querySelectorAll(
                '[data-testid="result-workspace-table"] [data-testid="data-table-cell"]',
              ),
            ).some((cell) => cell.textContent?.trim() === 'auto-row-96'),
          ),
        { timeout: 10000, timeoutMsg: 'the final SQLite result row did not scroll into view' },
      );

      await (await $('[data-testid="result-find-toggle"]')).click();
      const needle = await $('[data-testid="result-find-needle"]');
      await needle.waitForDisplayed({ timeout: 5000 });
      await needle.setValue('auto-row-96');
      await browser.waitUntil(
        async () => {
          return browser.execute(() => {
            const values = Array.from(
              document.querySelectorAll(
                '[data-testid="result-workspace-table"] [data-testid="data-table-cell"]',
              ),
            ).map((cell) => cell.textContent?.trim() ?? '');
            return values.includes('96') && values.includes('auto-row-96');
          });
        },
        { timeout: 10000, timeoutMsg: 'Find did not keep the final result row visible' },
      );
      const count = await $('[data-testid="result-find-count"]').getText();
      expect(count).toMatch(/1.*96/);
      await browser.waitUntil(
        async () =>
          browser.execute(() => {
            const grid = document.querySelector('[data-testid="result-grid-scroll"]');
            const cell = grid
              ? Array.from(grid.querySelectorAll('[data-testid="data-table-cell"]')).find(
                  (candidate) => candidate.textContent?.trim() === 'auto-row-96',
                )
              : null;
            if (!cell || !grid) return false;
            const cellRect = cell.getBoundingClientRect();
            const gridRect = grid.getBoundingClientRect();
            return cellRect.top >= gridRect.top && cellRect.bottom <= gridRect.bottom;
          }),
        {
          timeout: 5000,
          timeoutMsg: 'Find did not scroll the matching row into the result viewport',
        },
      );
      const findMetrics = await browser.execute(() => {
        const table = document.querySelector('[data-testid="result-workspace-table"]');
        const cell = table
          ? Array.from(table.querySelectorAll('[data-testid="data-table-cell"]')).find(
              (candidate) => candidate.textContent?.trim() === 'auto-row-96',
            )
          : null;
        const scrollTargets = table
          ? [table, ...Array.from(table.querySelectorAll('*'))].filter(
              (element): element is HTMLElement =>
                element instanceof HTMLElement &&
                ['auto', 'scroll'].includes(getComputedStyle(element).overflowY) &&
                element.scrollHeight > element.clientHeight + 1,
            )
          : [];
        const grid = scrollTargets.sort(
          (left, right) =>
            right.scrollHeight - right.clientHeight - (left.scrollHeight - left.clientHeight),
        )[0];
        if (!cell || !grid) return null;
        const cellRect = cell.getBoundingClientRect();
        const gridRect = grid.getBoundingClientRect();
        const scrollDebug = scrollTargets.map((target) => {
          const rect = target.getBoundingClientRect();
          return {
            testId: target.dataset.testid ?? null,
            className: target.className,
            rect: [rect.x, rect.y, rect.width, rect.height],
            scrollTop: target.scrollTop,
            scrollHeight: target.scrollHeight,
            clientHeight: target.clientHeight,
          };
        });
        const cellParents: Array<Record<string, unknown>> = [];
        let parent: HTMLElement | null = cell;
        while (parent && parent !== table) {
          const rect = parent.getBoundingClientRect();
          cellParents.push({
            testId: parent.dataset.testid ?? null,
            className: parent.className,
            rect: [rect.x, rect.y, rect.width, rect.height],
            transform: getComputedStyle(parent).transform,
          });
          parent = parent.parentElement;
        }
        return {
          cell: [cellRect.x, cellRect.y, cellRect.width, cellRect.height],
          grid: [gridRect.x, gridRect.y, gridRect.width, gridRect.height],
          scrollTop: grid.scrollTop,
          scrollDebug,
          cellParents,
          cellVisible: cellRect.top >= gridRect.top && cellRect.bottom <= gridRect.bottom,
        };
      });
      if (artifactDirectory) {
        fs.mkdirSync(artifactDirectory, { recursive: true });
        await browser.saveScreenshot(
          path.join(artifactDirectory, 'react-result-96-rows-960x640.png'),
        );
        fs.writeFileSync(
          path.join(artifactDirectory, 'react-result-96-rows-960x640.json'),
          `${JSON.stringify({ ...initial, findCount: count, findMetrics }, null, 2)}\n`,
        );
      }
      expect(findMetrics?.cellVisible).toBe(true);
      await (await $('[data-testid="result-find-close"]')).click();
      await browser.waitUntil(
        async () => !(await $('[data-testid="result-find-bar"]').isExisting()),
        { timeout: 5000, timeoutMsg: 'closing Find did not return to all loaded result rows' },
      );
      await (await $('[data-testid="result-find-toggle"]')).click();
      await (await $('[data-testid="result-find-needle"]')).setValue('auto-row-1');
      await browser.waitUntil(
        async () =>
          browser.execute(() =>
            document
              .querySelector('[data-testid="result-find-count"]')
              ?.textContent?.includes('10'),
          ),
        { timeout: 5000, timeoutMsg: 'Find did not show the ten matching rows' },
      );
      await browser.waitUntil(
        async () =>
          browser.execute(() => {
            const grid = document.querySelector('[data-testid="result-grid-scroll"]');
            const cell = grid
              ? Array.from(grid.querySelectorAll('[data-testid="data-table-cell"]')).find(
                  (candidate) => candidate.textContent?.trim() === 'auto-row-10',
                )
              : null;
            if (!cell || !grid) return false;
            const cellRect = cell.getBoundingClientRect();
            const gridRect = grid.getBoundingClientRect();
            return cellRect.top >= gridRect.top && cellRect.bottom <= gridRect.bottom;
          }),
        { timeout: 5000, timeoutMsg: 'Find did not scroll the first ten-row match into view' },
      );
    } finally {
      await browser.setWindowSize(originalSize.width, originalSize.height);
    }
  });

  it(`keeps multiple result tabs and their active data inside a 760x640 ${THEME_LABEL} viewport`, async () => {
    const originalSize = await browser.getWindowSize();
    try {
      await browser.setWindowSize(760, 640);
      await browser.waitUntil(
        async () => browser.execute(() => window.innerWidth === 760 && window.innerHeight === 640),
        { timeout: 5000, timeoutMsg: 'React/Tauri did not reach the 760x640 viewport' },
      );
      await openQueryTab();
      await executeSQLChecked(
        'SELECT id, customer_name FROM customers WHERE id = 1; ' +
          'SELECT id, customer_name FROM customers WHERE id = 2',
      );

      const firstTab = await $('[data-testid="query-result-tab-1"]');
      const secondTab = await $('[data-testid="query-result-tab-2"]');
      await firstTab.waitForDisplayed({ timeout: 10000 });
      await secondTab.waitForDisplayed({ timeout: 10000 });
      const firstValues = await browser.execute(() =>
        Array.from(
          document.querySelectorAll(
            '[data-testid="result-workspace-table"] [data-testid="data-table-cell"]',
          ),
        ).map((cell) => cell.textContent?.trim() ?? ''),
      );
      expect(firstValues).toEqual(['1', 'fixture-ada']);

      await secondTab.click();
      await browser.waitUntil(
        async () =>
          browser.execute(() =>
            Array.from(
              document.querySelectorAll(
                '[data-testid="result-workspace-table"] [data-testid="data-table-cell"]',
              ),
            ).some((cell) => cell.textContent?.trim() === 'fixture-lin'),
          ),
        { timeout: 5000, timeoutMsg: 'second result tab did not display its own result' },
      );
      const secondValues = await browser.execute(() =>
        Array.from(
          document.querySelectorAll(
            '[data-testid="result-workspace-table"] [data-testid="data-table-cell"]',
          ),
        ).map((cell) => cell.textContent?.trim() ?? ''),
      );
      expect(secondValues).toEqual(['2', 'fixture-lin']);

      const geometry = await browser.execute(() => {
        const result = document.querySelector('[data-testid="query-results-host"]');
        const tabs = document.querySelector('[data-testid="query-result-tab-1"]')?.parentElement;
        const bounds = (element: Element | null) => {
          if (!element) return null;
          const { left, right, top, bottom } = element.getBoundingClientRect();
          return { left, right, top, bottom };
        };
        return {
          viewport: { width: window.innerWidth, height: window.innerHeight },
          documentWidth: document.documentElement.scrollWidth,
          result: bounds(result),
          tabs: bounds(tabs ?? null),
        };
      });
      expect(geometry.viewport).toEqual({ width: 760, height: 640 });
      expect(geometry.documentWidth).toBeLessThanOrEqual(geometry.viewport.width);
      expect(geometry.result?.left ?? -1).toBeGreaterThanOrEqual(0);
      expect(geometry.result?.right ?? Infinity).toBeLessThanOrEqual(geometry.viewport.width);
      expect(geometry.tabs?.left ?? -1).toBeGreaterThanOrEqual(0);
      expect(geometry.tabs?.right ?? Infinity).toBeLessThanOrEqual(geometry.viewport.width);
    } finally {
      await browser.setWindowSize(originalSize.width, originalSize.height);
    }
  });

  it('copies a result cell through its context menu', async () => {
    await executeSQLChecked('SELECT id, customer_name FROM customers WHERE id <= 2 ORDER BY id');
    await (
      await $('[data-testid="result-workspace-table"] [data-testid="data-table-cell"]')
    ).waitForDisplayed({ timeout: 10000 });

    const clipboardInstalled = await browser.execute(() => {
      const testWindow = window as ClipboardCaptureWindow;
      testWindow.__queryResultsCopiedText = undefined;
      try {
        Object.defineProperty(navigator, 'clipboard', {
          configurable: true,
          value: {
            writeText: async (text: string) => {
              testWindow.__queryResultsCopiedText = text;
            },
          },
        });
        return true;
      } catch {
        return false;
      }
    });
    expect(clipboardInstalled).toBe(true);

    const menuOpened = await browser.execute(() => {
      const cell = document.querySelector<HTMLElement>(
        '[data-testid="result-workspace-table"] [data-testid="data-table-cell"]',
      );
      if (!cell) return false;
      const rect = cell.getBoundingClientRect();
      cell.dispatchEvent(
        new MouseEvent('contextmenu', {
          bubbles: true,
          cancelable: true,
          clientX: rect.left + rect.width / 2,
          clientY: rect.top + rect.height / 2,
        }),
      );
      return true;
    });
    expect(menuOpened).toBe(true);
    await (await $('[data-testid="web-context-menu"]')).waitForDisplayed({ timeout: 5000 });
    await (await $('[data-testid="web-context-item-copy"]')).click();
    await browser.waitUntil(
      async () =>
        browser.execute(() => (window as ClipboardCaptureWindow).__queryResultsCopiedText === '1'),
      { timeout: 5000, timeoutMsg: 'Copy did not write the selected query result cell' },
    );
    expect(
      await browser.execute(
        () => (window as ClipboardCaptureWindow).__queryResultsCopiedText ?? null,
      ),
    ).toBe('1');

    if (artifactDirectory) {
      fs.mkdirSync(artifactDirectory, { recursive: true });
      await browser.saveScreenshot(
        path.join(artifactDirectory, 'react-result-cell-copy-960x720.png'),
      );
      fs.writeFileSync(
        path.join(artifactDirectory, 'react-result-cell-copy.json'),
        `${JSON.stringify({ copiedCell: '1', viewport: await browser.getWindowSize() }, null, 2)}\n`,
      );
    }
  });

  it('exports the current query result rows to CSV through the Host save dialog', async () => {
    await executeSQLChecked('SELECT id, customer_name FROM customers WHERE id <= 2 ORDER BY id');
    const output = path.join(root, 'query-result.csv');
    await invokeBackend('test_reset_dialog_queue');
    await invokeBackend('test_inject_dialog_result', { result: { path: output } });
    try {
      const opened = await browser.execute(() => {
        const button = document.querySelector<HTMLButtonElement>(
          '[data-testid="data-table-export"]',
        );
        button?.click();
        return button !== null;
      });
      expect(opened).toBe(true);
      await (await $('[data-testid="data-export-dialog"]')).waitForDisplayed({ timeout: 5000 });
      const preview = await browser.execute(
        () => document.querySelector('[data-testid="data-export-dialog"]')?.textContent ?? '',
      );
      expect(preview).toContain('Will export 2 rows, 2 columns');
      expect(preview).toContain('CSV');

      const exportClicked = await browser.execute(() => {
        const dialog = document.querySelector<HTMLElement>('[data-testid="data-export-dialog"]');
        const button = Array.from(dialog?.querySelectorAll<HTMLButtonElement>('button') ?? []).find(
          (item) => item.textContent?.trim() === 'Export',
        );
        button?.click();
        return button !== undefined;
      });
      expect(exportClicked).toBe(true);
      await browser.waitUntil(async () => fs.existsSync(output), {
        timeout: 10000,
        interval: 100,
        timeoutMsg: 'query result CSV was not saved',
      });
      await browser.waitUntil(
        async () =>
          browser.execute(
            () =>
              document
                .querySelector('[data-testid="data-export-dialog"]')
                ?.textContent?.includes('Export completed successfully') ?? false,
          ),
        { timeout: 10000, timeoutMsg: 'query result export did not report success' },
      );
      const csv = fs.readFileSync(output, 'utf8');
      expect(csv).toBe('id,customer_name\n1,fixture-ada\n2,fixture-lin');

      if (artifactDirectory) {
        fs.mkdirSync(artifactDirectory, { recursive: true });
        fs.copyFileSync(output, path.join(artifactDirectory, 'react-query-result.csv'));
        await browser.saveScreenshot(
          path.join(artifactDirectory, 'react-query-result-export-success-960x720.png'),
        );
        fs.writeFileSync(
          path.join(artifactDirectory, 'react-query-result-export.json'),
          `${JSON.stringify({ csv, outputBytes: Buffer.byteLength(csv) }, null, 2)}\n`,
        );
      }
    } finally {
      const collapse = await $('button[title="Collapse"]');
      if (await collapse.isExisting()) await collapse.click().catch(() => undefined);
      await invokeBackend('test_reset_dialog_queue').catch(() => undefined);
    }
  });

  it('exports the current result chart to a real PNG through the Host save dialog', async () => {
    await executeSQLChecked('SELECT id, customer_name FROM customers WHERE id <= 2 ORDER BY id');
    const output = path.join(root, 'query-result-chart.png');
    await invokeBackend('test_reset_dialog_queue');
    await invokeBackend('test_inject_dialog_result', { result: { path: output } });
    try {
      await (await $('[data-testid="result-workspace-view-chart"]')).click();
      await $('[class*="recharts-wrapper"]').waitForExist({ timeout: 10000 });
      await (await $('button[title="Expand"]')).click();
      await $('button*=PNG').waitForDisplayed({ timeout: 5000 });
      await (await $('button*=PNG')).click();
      await browser.waitUntil(async () => fs.existsSync(output) && fs.statSync(output).size > 32, {
        timeout: 30000,
        interval: 100,
        timeoutMsg: 'query chart PNG was not saved',
      });
      const png = fs.readFileSync(output);
      expect([...png.subarray(0, 8)]).toEqual([137, 80, 78, 71, 13, 10, 26, 10]);
    } finally {
      await invokeBackend('test_reset_dialog_queue').catch(() => undefined);
    }
  });
});
