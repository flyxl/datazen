import { browser, $, expect } from '@wdio/globals';
import fs from 'node:fs';
import { createRequire } from 'node:module';
import os from 'node:os';
import path from 'node:path';
import {
  clickCardConnectButton,
  clickNavigatorRefresh,
  clickTableInSidebar,
  closeExtraWindows,
  invokeBackend,
  switchSubTab,
  waitForNewQueryButton,
  waitForTableInSidebar,
} from '../helpers.js';

const CONNECTION_ID = 'e2e_table_data_layout_parity';
const CONNECTION_NAME = 'Rune SQLite E2E';
const EMPTY_TABLE = 'empty_customers';
const THEME_MODE = process.env.E2E_THEME_MODE === 'dark' ? 'dark' : 'light';
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'datazen-table-data-layout-'));
const databasePath = path.join(root, 'customers.sqlite');
const require = createRequire(import.meta.url);

interface SQLiteFixtureDatabase {
  exec(sql: string): void;
  prepare(sql: string): { all(): Array<Record<string, unknown>> };
  close(): void;
}

interface SQLiteFixtureConstructor {
  new (filename: string): SQLiteFixtureDatabase;
}

function createCustomersFixture(): void {
  const Database = require('better-sqlite3') as SQLiteFixtureConstructor;
  const database = new Database(databasePath);
  try {
    database.exec(`
      CREATE TABLE customers (id INTEGER PRIMARY KEY, customer_name TEXT NOT NULL);
      INSERT INTO customers VALUES (1, 'fixture-ada'), (2, 'fixture-lin');
      CREATE TABLE ${EMPTY_TABLE} (id INTEGER PRIMARY KEY, customer_name TEXT NOT NULL);
    `);
  } finally {
    database.close();
  }
}

async function clearTestCustomerColumnLayout(): Promise<void> {
  await browser.execute(
    (connectionId: string, tableName: string) => {
      const prefix = 'datazen:table-columns:v1:';
      for (const key of Object.keys(localStorage)) {
        if (!key.startsWith(prefix)) continue;
        try {
          const identity = JSON.parse(key.slice(prefix.length)) as unknown[];
          if (identity[0] === connectionId && identity[identity.length - 1] === tableName) {
            localStorage.removeItem(key);
          }
        } catch {
          // A malformed unrelated layout preference is not this fixture's key.
        }
      }
    },
    CONNECTION_ID,
    'customers',
  );
}

function readCustomerRows(): Array<Record<string, unknown>> {
  const Database = require('better-sqlite3') as SQLiteFixtureConstructor;
  const database = new Database(databasePath);
  try {
    return database.prepare('SELECT id, customer_name FROM customers ORDER BY id').all();
  } finally {
    database.close();
  }
}

describe(`Table data ${THEME_MODE} Native/React layout parity`, () => {
  let mainWindow: string | undefined;

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    createCustomersFixture();
    await invokeBackend('delete_connection', { id: CONNECTION_ID }).catch(() => {});
    const settings = await invokeBackend<Record<string, unknown>>('get_host_settings');
    const currentTheme =
      typeof settings.theme === 'object' && settings.theme !== null
        ? (settings.theme as Record<string, unknown>)
        : {};
    await invokeBackend('save_host_settings', {
      settings: {
        ...settings,
        defaultPageSize: 25,
        language: 'zh-CN',
        theme: { ...currentTheme, mode: THEME_MODE, packId: null },
      },
    });
    await invokeBackend('save_connection', {
      config: {
        id: CONNECTION_ID,
        name: CONNECTION_NAME,
        databaseType: 'sqlite',
        host: '',
        port: 0,
        username: '',
        password: '',
        database: databasePath,
        sslMode: 'disable',
      },
    });
    await browser.execute(() => location.reload());
    await $('[data-testid="workspace-nav-databases"]').waitForDisplayed({ timeout: 15000 });
    expect(await clickCardConnectButton(CONNECTION_NAME)).toBe(true);
    await waitForNewQueryButton(20000);
    await clearTestCustomerColumnLayout();

    await clickNavigatorRefresh();
    await waitForTableInSidebar('customers');
    await clickTableInSidebar('customers');
    await switchSubTab('data');
    await browser.waitUntil(
      async () =>
        browser.execute(
          () => document.querySelectorAll('[data-testid="data-table-cell"]').length >= 4,
        ),
      { timeout: 15000, timeoutMsg: 'SQLite customers grid did not load' },
    );
  });

  after(async () => {
    if (mainWindow) {
      await invokeBackend('test_reset_dialog_queue').catch(() => {});
      await closeExtraWindows(mainWindow).catch(() => {});
      await browser.switchToWindow(mainWindow).catch(() => {});
      await clearTestCustomerColumnLayout().catch(() => {});
      await browser
        .execute((name: string) => {
          const row = Array.from(document.querySelectorAll<HTMLElement>('[data-conn-item]')).find(
            (item) => item.getAttribute('data-conn-name') === name,
          );
          row?.dispatchEvent(
            new MouseEvent('contextmenu', {
              bubbles: true,
              cancelable: true,
              button: 2,
              clientX: 8,
              clientY: 8,
            }),
          );
        }, CONNECTION_NAME)
        .catch(() => {});
      const canDisconnect = await browser
        .waitUntil(
          async () =>
            browser.execute(
              () => document.querySelector('[data-testid="web-context-item-disconnect"]') !== null,
            ),
          { timeout: 3000, interval: 100, timeoutMsg: 'Disconnect menu item did not appear' },
        )
        .then(() => true)
        .catch(() => false);
      if (canDisconnect) {
        await browser.execute(() => {
          document
            .querySelector<HTMLButtonElement>('[data-testid="web-context-item-disconnect"]')
            ?.click();
        });
        await browser.waitUntil(
          async () =>
            browser.execute(
              () => document.querySelector('[data-testid="web-context-menu"]') === null,
            ),
          { timeout: 3000, interval: 100, timeoutMsg: 'Disconnect context menu did not close' },
        );
      }
      await invokeBackend('delete_connection', { id: CONNECTION_ID }).catch(() => {});
    }
    fs.rmSync(root, { recursive: true, force: true });
  });

  it('renders the shared two-row SQLite fixture at the configured size', async () => {
    const size = await browser.getWindowSize();
    const [expectedWidth, expectedHeight] = (process.env.DATAZEN_E2E_TABLE_DATA_SIZE ?? '960x640')
      .split('x')
      .map(Number);
    expect(size).toEqual({ width: expectedWidth, height: expectedHeight });

    const values = await browser.execute(() => {
      const visible = (column: string) =>
        Array.from(
          document.querySelectorAll<HTMLElement>(
            `[data-testid="data-table-cell"][data-dt-col="${column}"]`,
          ),
        )
          .filter((cell) => cell.offsetParent !== null)
          .map((cell) => (cell.textContent ?? '').trim());
      return { ids: visible('id'), names: visible('customer_name') };
    });
    expect(values).toEqual({ ids: ['1', '2'], names: ['fixture-ada', 'fixture-lin'] });

    const geometry = await browser.execute(() => {
      const rect = (element: Element | null) => {
        if (!element) return null;
        const box = element.getBoundingClientRect();
        return [box.x, box.y, box.width, box.height].map((value) => Math.round(value * 10) / 10);
      };
      const selectAll = Array.from(
        document.querySelectorAll<HTMLInputElement>('input[type="checkbox"]'),
      ).find((input) => /全选|select all/i.test(input.closest('label')?.textContent ?? ''));
      return {
        filterToolbar: rect(
          document.querySelector('[data-testid="table-filter-toggle"]')?.parentElement ?? null,
        ),
        transactionControls: rect(document.querySelector('[data-testid="table-tx-controls"]')),
        selectionBar: rect(selectAll?.closest('label')?.parentElement ?? null),
        gridSurface: rect(document.querySelector('[data-dt-surface]')),
        firstCell: rect(document.querySelector('[data-testid="data-table-cell"]')),
        quickFilter: rect(document.querySelector('[data-testid="table-quick-filter"]')),
        subTabs: Array.from(document.querySelectorAll('[data-testid^="sub-tab-"]')).map((tab) => {
          const box = tab.getBoundingClientRect();
          return {
            height: Math.round(box.height * 10) / 10,
            scrollWidth: tab.parentElement?.scrollWidth ?? 0,
            clientWidth: tab.parentElement?.clientWidth ?? 0,
          };
        }),
        contextPathVisible: Boolean(
          document.querySelector<HTMLElement>('[data-testid="panel-context-path"]')?.offsetParent,
        ),
        themeDark:
          document.documentElement.classList.contains('dark') ||
          document.body.classList.contains('dark'),
      };
    });
    console.log(`Table data React geometry ${JSON.stringify(geometry)}`);
    expect(geometry.themeDark).toBe(THEME_MODE === 'dark');
    expect(geometry.quickFilter?.[2] ?? 0).toBeGreaterThanOrEqual(100);
    expect(geometry.subTabs.every((tab) => tab.height <= 38)).toBe(true);
    if (expectedWidth === 700) {
      expect(geometry.gridSurface?.[1] ?? 0).toBeGreaterThanOrEqual(299);
      expect(geometry.gridSurface?.[1] ?? 0).toBeLessThanOrEqual(303);
      expect(geometry.contextPathVisible).toBe(false);
      expect(geometry.subTabs.every((tab) => tab.scrollWidth === tab.clientWidth)).toBe(true);
    } else {
      expect(geometry.contextPathVisible).toBe(true);
    }

    const screenshotDir = process.env.DATAZEN_E2E_TABLE_DATA_SHOTS;
    if (screenshotDir) {
      fs.mkdirSync(screenshotDir, { recursive: true });
      await browser.saveScreenshot(path.join(screenshotDir, 'customers-table-data-react.png'));
    }
  });

  it('opens and cancels the shared table export dialog without writing', async () => {
    const filesBefore = fs.readdirSync(root).sort();
    const rowsBefore = readCustomerRows();
    const opened = await browser.execute(() => {
      const trigger = document.querySelector<HTMLButtonElement>(
        '[data-testid="data-table-export"]',
      );
      trigger?.focus();
      trigger?.click();
      return trigger !== null;
    });
    expect(opened).toBe(true);

    const dialog = await $('[data-testid="data-export-dialog"]');
    await dialog.waitForDisplayed({ timeout: 5000 });
    const preview = await browser.execute(() => {
      const dialog = document.querySelector<HTMLElement>('[data-testid="data-export-dialog"]');
      const text = (dialog?.textContent ?? '').replace(/\s+/g, ' ').trim();
      return {
        text,
        columnCount: dialog?.querySelectorAll('input[type="checkbox"]').length ?? 0,
      };
    });
    expect(preview.text).toContain('将导出 2 行 2 列');
    expect(preview.text).toContain('CSV');
    expect(preview.columnCount).toBe(2);

    const cancelled = await browser.execute(() => {
      const dialog = document.querySelector<HTMLElement>('[data-testid="data-export-dialog"]');
      const button = Array.from(dialog?.querySelectorAll<HTMLButtonElement>('button') ?? []).find(
        (item) => item.textContent?.trim() === '取消',
      );
      button?.click();
      return button !== undefined;
    });
    expect(cancelled).toBe(true);
    await browser.waitUntil(
      async () =>
        browser.execute(
          () => document.querySelector('[data-testid="data-export-dialog"]') === null,
        ),
      { timeout: 5000, timeoutMsg: 'React table export dialog did not close after cancel' },
    );
    expect(await browser.execute(() => document.activeElement?.getAttribute('data-testid'))).toBe(
      'data-table-export',
    );
    expect(readCustomerRows()).toEqual(rowsBefore);
    expect(fs.readdirSync(root).sort()).toEqual(filesBefore);
  });

  it('exports the loaded table rows through the injected desktop save dialog', async () => {
    const destination = path.join(root, 'customers.csv');
    const rowsBefore = readCustomerRows();
    await invokeBackend('test_reset_dialog_queue');
    await invokeBackend('test_inject_dialog_result', { result: { path: destination } });

    const opened = await browser.execute(() => {
      const trigger = document.querySelector<HTMLButtonElement>(
        '[data-testid="data-table-export"]',
      );
      trigger?.focus();
      trigger?.click();
      return trigger !== null;
    });
    expect(opened).toBe(true);
    const dialog = await $('[data-testid="data-export-dialog"]');
    await dialog.waitForDisplayed({ timeout: 5000 });
    const exported = await browser.execute(() => {
      const dialog = document.querySelector<HTMLElement>('[data-testid="data-export-dialog"]');
      const button = Array.from(dialog?.querySelectorAll<HTMLButtonElement>('button') ?? []).find(
        (item) => item.textContent?.trim() === '导出',
      );
      button?.click();
      return button !== undefined;
    });
    expect(exported).toBe(true);

    await browser.waitUntil(async () => fs.existsSync(destination), {
      timeout: 8000,
      interval: 100,
      timeoutMsg: 'React table export did not create the CSV file',
    });
    await browser.waitUntil(
      async () =>
        browser.execute(
          () =>
            document
              .querySelector('[data-testid="data-export-dialog"]')
              ?.textContent?.includes('导出成功') ?? false,
        ),
      { timeout: 8000, interval: 100, timeoutMsg: 'React table export did not report success' },
    );
    expect(fs.readFileSync(destination, 'utf-8')).toBe(
      'id,customer_name\n1,fixture-ada\n2,fixture-lin',
    );
    expect(readCustomerRows()).toEqual(rowsBefore);

    const closed = await browser.execute(() => {
      const dialog = document.querySelector<HTMLElement>('[data-testid="data-export-dialog"]');
      const button = Array.from(dialog?.querySelectorAll<HTMLButtonElement>('button') ?? []).find(
        (item) => item.textContent?.trim() === '关闭',
      );
      button?.click();
      return button !== undefined;
    });
    expect(closed).toBe(true);
    await browser.waitUntil(
      async () =>
        browser.execute(
          () => document.querySelector('[data-testid="data-export-dialog"]') === null,
        ),
      { timeout: 5000, timeoutMsg: 'React table export success dialog did not close' },
    );
    expect(await browser.execute(() => document.activeElement?.getAttribute('data-testid'))).toBe(
      'data-table-export',
    );
    await invokeBackend('test_reset_dialog_queue');
  });

  it('keeps the React table export form open and reports a save failure', async () => {
    const missingParent = path.join(root, 'missing-export-parent');
    const destination = path.join(missingParent, 'failed.csv');
    await invokeBackend('test_reset_dialog_queue');
    await invokeBackend('test_inject_dialog_result', { result: { path: destination } });

    const opened = await browser.execute(() => {
      const trigger = document.querySelector<HTMLButtonElement>(
        '[data-testid="data-table-export"]',
      );
      trigger?.focus();
      trigger?.click();
      return trigger !== null;
    });
    expect(opened).toBe(true);
    const dialog = await $('[data-testid="data-export-dialog"]');
    await dialog.waitForDisplayed({ timeout: 5000 });
    const exported = await browser.execute(() => {
      const dialog = document.querySelector<HTMLElement>('[data-testid="data-export-dialog"]');
      const button = Array.from(dialog?.querySelectorAll<HTMLButtonElement>('button') ?? []).find(
        (item) => item.textContent?.trim() === '导出',
      );
      button?.click();
      return button !== undefined;
    });
    expect(exported).toBe(true);
    await browser.waitUntil(
      async () =>
        browser.execute(
          () => document.querySelector('[data-testid="copyable-error-message"]') !== null,
        ),
      { timeout: 8000, interval: 100, timeoutMsg: 'React table export failure was not shown' },
    );
    expect(fs.existsSync(destination)).toBe(false);
    expect(fs.existsSync(missingParent)).toBe(false);
    expect(
      await browser.execute(
        () => document.querySelector('[data-testid="data-export-dialog"]') !== null,
      ),
    ).toBe(true);
    await invokeBackend('test_reset_dialog_queue');
    await browser.execute(() => {
      const dialog = document.querySelector<HTMLElement>('[data-testid="data-export-dialog"]');
      const button = Array.from(dialog?.querySelectorAll<HTMLButtonElement>('button') ?? []).find(
        (item) => item.textContent?.trim() === '取消',
      );
      button?.click();
    });
    await browser.waitUntil(
      async () =>
        browser.execute(
          () => document.querySelector('[data-testid="data-export-dialog"]') === null,
        ),
      { timeout: 5000, timeoutMsg: 'React table export failure dialog did not close' },
    );
  });

  it('uses the same single, range, toggle and select-all row model', async () => {
    const reset = await browser.execute(() => {
      const surface = document.querySelector('[data-dt-surface]');
      surface?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
      return surface !== null;
    });
    expect(reset).toBe(true);

    const snapshot = async () =>
      browser.execute(() => {
        type Slice = { rows: unknown[]; selectedRows: Set<number> };
        const store = (
          window as unknown as {
            __tableDataStore?: { getState: () => { byPanel: Map<string, Slice> } };
          }
        ).__tableDataStore;
        const slice =
          store && [...store.getState().byPanel.values()].find((item) => item.rows.length > 0);
        return slice ? [...slice.selectedRows].sort((a, b) => a - b) : null;
      });

    const clickRow = async (
      index: number,
      modifiers: { metaKey?: boolean; shiftKey?: boolean } = {},
    ) => {
      const clicked = await browser.execute(
        (rowIndex: number, flags: { metaKey?: boolean; shiftKey?: boolean }) => {
          const button = document.querySelector<HTMLButtonElement>(
            `[data-dt-row-view="${rowIndex}"] [role="rowheader"] button`,
          );
          button?.dispatchEvent(
            new MouseEvent('click', {
              bubbles: true,
              cancelable: true,
              metaKey: Boolean(flags.metaKey),
              ctrlKey: Boolean(flags.metaKey),
              shiftKey: Boolean(flags.shiftKey),
            }),
          );
          return button !== null;
        },
        index,
        modifiers,
      );
      expect(clicked).toBe(true);
      await browser.pause(150);
    };

    await clickRow(0);
    expect(await snapshot()).toEqual([0]);
    await clickRow(1, { shiftKey: true });
    expect(await snapshot()).toEqual([0, 1]);
    await clickRow(1, { metaKey: true });
    expect(await snapshot()).toEqual([0]);

    const selectAll = await browser.execute(() => {
      const checkbox = Array.from(
        document.querySelectorAll<HTMLInputElement>('input[type="checkbox"]'),
      ).find((input) => /全选|select all/i.test(input.closest('label')?.textContent ?? ''));
      checkbox?.click();
      return checkbox !== null;
    });
    expect(selectAll).toBe(true);
    await browser.pause(150);
    expect(await snapshot()).toEqual([0, 1]);

    const selectionLabel = await browser.execute(() => {
      const bar =
        document.querySelector('[data-testid="data-table-selection-summary"]')?.parentElement ??
        document.querySelector('input[type="checkbox"]')?.closest('label')?.parentElement
          ?.parentElement;
      return (bar?.textContent ?? '').replace(/\s+/g, ' ').trim();
    });
    expect(selectionLabel).toContain('全选');

    await browser.execute(() => {
      const checkbox = Array.from(
        document.querySelectorAll<HTMLInputElement>('input[type="checkbox"]'),
      ).find((input) => /全选|select all/i.test(input.closest('label')?.textContent ?? ''));
      checkbox?.click();
    });
    await browser.pause(150);
    expect(await snapshot()).toEqual([]);
  });

  it('applies, rejects and clears a quick SQL filter without losing the last result', async () => {
    const quickFilter = await $('[data-testid="table-quick-filter"]');
    await quickFilter.waitForDisplayed({ timeout: 5000 });
    const visibleValues = (column: string) =>
      browser.execute(
        (name: string) =>
          Array.from(
            document.querySelectorAll<HTMLElement>(
              `[data-testid="data-table-cell"][data-dt-col="${name}"]`,
            ),
          )
            .filter((cell) => cell.offsetParent !== null)
            .map((cell) => (cell.textContent ?? '').trim()),
        column,
      );

    await quickFilter.setValue("customer_name = 'fixture-ada'");
    await browser.keys('Enter');
    await browser.waitUntil(async () => (await visibleValues('id')).join(',') === '1', {
      timeout: 8000,
      timeoutMsg: 'SQLite quick filter did not keep the matching row',
    });
    expect(await visibleValues('customer_name')).toEqual(['fixture-ada']);

    await quickFilter.setValue('missing = 1');
    await browser.keys('Enter');
    await browser.waitUntil(
      async () => (await quickFilter.getAttribute('aria-invalid')) === 'true',
      { timeout: 5000, timeoutMsg: 'invalid quick filter did not expose its error state' },
    );
    expect(await visibleValues('id')).toEqual(['1']);
    expect(await visibleValues('customer_name')).toEqual(['fixture-ada']);

    await quickFilter.clearValue();
    await browser.keys('Enter');
    await browser.waitUntil(async () => (await visibleValues('id')).join(',') === '1,2', {
      timeout: 8000,
      timeoutMsg: 'clearing the quick filter did not restore both rows',
    });
    expect(await visibleValues('customer_name')).toEqual(['fixture-ada', 'fixture-lin']);
    expect(await quickFilter.getAttribute('aria-invalid')).toBeNull();
  });

  it('shows the empty state when a valid quick filter returns zero rows', async () => {
    const quickFilter = await $('[data-testid="table-quick-filter"]');
    await quickFilter.waitForDisplayed({ timeout: 5000 });
    await quickFilter.setValue("customer_name = 'missing-customer'");
    await browser.keys('Enter');

    const result = await browser.waitUntil(
      async () =>
        browser.execute(() => {
          const visible = (element: Element) =>
            element instanceof HTMLElement && element.offsetParent !== null;
          const status = Array.from(document.querySelectorAll<HTMLElement>('[role="status"]')).find(
            (element) => visible(element) && element.textContent?.includes('暂无可显示的行'),
          );
          const pager = Array.from(
            document.querySelectorAll<HTMLElement>('[data-testid="pagination-row-count"]'),
          ).find(visible);
          if (!status || !pager) return null;
          const cells = Array.from(
            document.querySelectorAll<HTMLElement>('[data-testid="data-table-cell"]'),
          ).filter(visible);
          return {
            status: status.textContent?.replace(/\s+/g, ' ').trim() ?? '',
            pager: pager.textContent?.replace(/\s+/g, ' ').trim() ?? '',
            cells: cells.length,
          };
        }),
      { timeout: 10000, timeoutMsg: 'the zero-result table filter did not show the empty state' },
    );
    expect(result.status).toContain('暂无可显示的行');
    expect(result.status).toContain('此查询没有返回任何行。');
    expect(result.pager).toMatch(/0\s*[-–]\s*0\s*\/\s*0/);
    expect(result.cells).toBe(0);

    await quickFilter.clearValue();
    await browser.keys('Enter');
    await browser.waitUntil(
      async () =>
        browser.execute(
          () =>
            Array.from(
              document.querySelectorAll<HTMLElement>(
                '[data-testid="data-table-cell"][data-dt-col="id"]',
              ),
            )
              .filter((cell) => cell.offsetParent !== null)
              .map((cell) => (cell.textContent ?? '').trim())
              .join(',') === '1,2',
        ),
      { timeout: 10000, timeoutMsg: 'clearing the zero-result filter did not restore the fixture' },
    );
  });

  it('shows a stable empty table and zero-row pager for the shared SQLite fixture', async () => {
    await waitForTableInSidebar(EMPTY_TABLE);
    await clickTableInSidebar(EMPTY_TABLE);
    await switchSubTab('data');

    const emptyState = await browser.waitUntil(
      async () =>
        browser.execute(() => {
          const visible = (element: Element) =>
            element instanceof HTMLElement && element.offsetParent !== null;
          const status = Array.from(document.querySelectorAll<HTMLElement>('[role="status"]')).find(
            (element) => visible(element) && element.textContent?.includes('暂无可显示的行'),
          );
          const pager = Array.from(
            document.querySelectorAll<HTMLElement>('[data-testid="pagination-row-count"]'),
          ).find(visible);
          if (!status || !pager) return null;
          const surface = Array.from(
            document.querySelectorAll<HTMLElement>('[data-dt-surface]'),
          ).find(visible);
          const cells = Array.from(
            document.querySelectorAll<HTMLElement>('[data-testid="data-table-cell"]'),
          ).filter(visible);
          const statusRect = status.getBoundingClientRect();
          const rect = surface?.getBoundingClientRect();
          return {
            status: status.textContent?.replace(/\s+/g, ' ').trim() ?? '',
            pager: pager.textContent?.replace(/\s+/g, ' ').trim() ?? '',
            cells: cells.length,
            statusRect: [statusRect.x, statusRect.y, statusRect.width, statusRect.height],
            surface: rect ? [rect.x, rect.y, rect.width, rect.height] : null,
            surfaceClientWidth: surface?.clientWidth ?? 0,
          };
        }),
      { timeout: 10000, timeoutMsg: 'the real SQLite empty-table state did not settle' },
    );
    console.log(`Table data React empty-state geometry ${JSON.stringify(emptyState)}`);

    expect(emptyState.status).toContain('暂无可显示的行');
    expect(emptyState.status).toContain('此查询没有返回任何行。');
    expect(emptyState.pager).toMatch(/0\s*[-–]\s*0\s*\/\s*0/);
    expect(emptyState.cells).toBe(0);
    expect(emptyState.surface?.[2]).toBeGreaterThan(0);
    expect(emptyState.surface?.[3]).toBeGreaterThan(0);
    expect(
      Math.abs(
        emptyState.statusRect[0] +
          emptyState.statusRect[2] / 2 -
          (emptyState.surface![0] + emptyState.surfaceClientWidth / 2),
      ),
    ).toBeLessThanOrEqual(1);
    expect(emptyState.statusRect[1] - emptyState.surface![1]).toBe(69);
    expect(emptyState.statusRect[3]).toBe(112);

    const screenshotDir = process.env.DATAZEN_E2E_TABLE_DATA_SHOTS;
    if (screenshotDir) {
      fs.mkdirSync(screenshotDir, { recursive: true });
      await browser.saveScreenshot(
        path.join(screenshotDir, 'empty-customers-table-data-react.png'),
      );
    }
  });

  it('resizes the same data column and persists its width without changing SQLite rows', async () => {
    const customerTabSelected = await browser.execute(() => {
      const tab = Array.from(
        document.querySelectorAll<HTMLButtonElement>('[data-testid="panel-tab-select"]'),
      ).find((element) => {
        const label = element.getAttribute('aria-label')?.trim() ?? '';
        return label === 'customers' || label.endsWith(' · customers');
      });
      tab?.click();
      return tab !== undefined;
    });
    expect(customerTabSelected).toBe(true);
    await switchSubTab('data');
    await browser.waitUntil(
      async () =>
        browser.execute(
          () =>
            Array.from(
              document.querySelectorAll<HTMLElement>(
                '[data-testid="data-table-cell"][data-dt-col="customer_name"]',
              ),
            ).filter((element) => element.offsetParent !== null).length > 0,
        ),
      { timeout: 8000, timeoutMsg: 'the exact customers tab did not restore its visible rows' },
    );

    const readRows = () => {
      const Database = require('better-sqlite3') as SQLiteFixtureConstructor;
      const database = new Database(databasePath);
      try {
        return database.prepare('SELECT id, customer_name FROM customers ORDER BY id').all();
      } finally {
        database.close();
      }
    };
    const rowsBefore = readRows();
    const before = await browser.waitUntil(
      async () =>
        browser.execute(() => {
          const header = Array.from(
            document.querySelectorAll<HTMLElement>('[data-col-header]'),
          ).find(
            (element) =>
              element.getAttribute('data-col-header') === 'customer_name' &&
              element.offsetParent !== null,
          );
          const cell = Array.from(
            document.querySelectorAll<HTMLElement>(
              '[data-testid="data-table-cell"][data-dt-col="customer_name"]',
            ),
          ).find((element) => element.offsetParent !== null);
          if (!header || !cell) return null;
          return {
            headerWidth: header.getBoundingClientRect().width,
            cellWidth: cell.getBoundingClientRect().width,
            hasResizeHandle: header.querySelector('.cursor-col-resize') !== null,
          };
        }),
      { timeout: 8000, timeoutMsg: 'customer_name header or resize handle did not mount' },
    );
    expect(before.hasResizeHandle).toBe(true);

    const delta = 42;
    const handlePoint = await browser.execute(() => {
      const header = Array.from(document.querySelectorAll<HTMLElement>('[data-col-header]')).find(
        (element) =>
          element.getAttribute('data-col-header') === 'customer_name' &&
          element.offsetParent !== null,
      );
      const handle = header?.querySelector<HTMLElement>('.cursor-col-resize');
      if (!header || !handle) return false;
      const rect = handle.getBoundingClientRect();
      return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
    });
    expect(handlePoint).not.toBe(false);

    const pointerDown = await browser.execute(
      (point: { x: number; y: number }) => {
        const header = Array.from(document.querySelectorAll<HTMLElement>('[data-col-header]')).find(
          (element) =>
            element.getAttribute('data-col-header') === 'customer_name' &&
            element.offsetParent !== null,
        );
        const handle = header?.querySelector<HTMLElement>('.cursor-col-resize');
        if (!handle) return false;
        handle.dispatchEvent(
          new PointerEvent('pointerdown', {
            bubbles: true,
            cancelable: true,
            pointerId: 1,
            pointerType: 'mouse',
            isPrimary: true,
            clientX: point.x,
            clientY: point.y,
          }),
        );
        return document.body.style.cursor;
      },
      handlePoint as { x: number; y: number },
    );
    expect(pointerDown).toBe('col-resize');

    await browser.execute(
      (point: { x: number; y: number; delta: number }) => {
        document.dispatchEvent(
          new PointerEvent('pointermove', {
            bubbles: true,
            cancelable: true,
            pointerId: 1,
            pointerType: 'mouse',
            isPrimary: true,
            clientX: point.x + point.delta,
            clientY: point.y,
          }),
        );
      },
      { ...(handlePoint as { x: number; y: number }), delta },
    );

    const resizedWidth = await browser.waitUntil(
      async () =>
        browser.execute(() => {
          const header = Array.from(
            document.querySelectorAll<HTMLElement>('[data-col-header]'),
          ).find(
            (element) =>
              element.getAttribute('data-col-header') === 'customer_name' &&
              element.offsetParent !== null,
          );
          return header?.getBoundingClientRect().width ?? null;
        }),
      { timeout: 8000, interval: 100, timeoutMsg: 'customer_name pointer move did not resize' },
    );
    expect(resizedWidth - before.headerWidth).toBeCloseTo(delta, 0);

    await browser.execute(
      (point: { x: number; y: number; delta: number }) => {
        document.dispatchEvent(
          new PointerEvent('pointerup', {
            bubbles: true,
            cancelable: true,
            pointerId: 1,
            pointerType: 'mouse',
            isPrimary: true,
            clientX: point.x + point.delta,
            clientY: point.y,
          }),
        );
      },
      { ...(handlePoint as { x: number; y: number }), delta },
    );

    const after = await browser.waitUntil(
      async () =>
        browser.execute(() => {
          const header = Array.from(
            document.querySelectorAll<HTMLElement>('[data-col-header]'),
          ).find(
            (element) =>
              element.getAttribute('data-col-header') === 'customer_name' &&
              element.offsetParent !== null,
          );
          const cell = Array.from(
            document.querySelectorAll<HTMLElement>(
              '[data-testid="data-table-cell"][data-dt-col="customer_name"]',
            ),
          ).find((element) => element.offsetParent !== null);
          if (!header || !cell) return null;
          const stored = Object.keys(localStorage)
            .filter((key) => key.startsWith('datazen:table-columns:v1:'))
            .map((key) => {
              try {
                return JSON.parse(localStorage.getItem(key) ?? '{}') as {
                  widths?: Record<string, number>;
                };
              } catch {
                return {};
              }
            });
          return {
            headerWidth: header.getBoundingClientRect().width,
            cellWidth: cell.getBoundingClientRect().width,
            persisted: stored.some(
              (layout) =>
                Math.abs(
                  (layout.widths?.customer_name ?? 0) - header.getBoundingClientRect().width,
                ) <= 1,
            ),
          };
        }),
      { timeout: 8000, timeoutMsg: 'customer_name column width did not settle after drag' },
    );

    expect(after.headerWidth - before.headerWidth).toBeCloseTo(delta, 0);
    expect(after.cellWidth).toBeCloseTo(after.headerWidth, 0);
    expect(after.persisted).toBe(true);
    expect(readRows()).toEqual(rowsBefore);
    const metrics = {
      viewport: await browser.getWindowSize(),
      before,
      after,
      delta,
      databaseRowsUnchanged: true,
    };
    const screenshotDir = process.env.DATAZEN_E2E_TABLE_DATA_SHOTS;
    if (screenshotDir) {
      fs.mkdirSync(screenshotDir, { recursive: true });
      fs.writeFileSync(
        path.join(screenshotDir, 'customers-resized-table-data-react-metrics.json'),
        JSON.stringify(metrics, null, 2),
      );
      await browser.saveScreenshot(
        path.join(screenshotDir, 'customers-resized-table-data-react.png'),
      );
    }
    console.log(`Table data React column-resize geometry ${JSON.stringify(metrics)}`);
  });
});
