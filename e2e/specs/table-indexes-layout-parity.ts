import { browser, $, $$, expect } from '@wdio/globals';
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
  waitForNewQueryButton,
  waitForTableInSidebar,
  switchSubTab,
} from '../helpers.js';

const CONNECTION_ID = 'e2e_table_indexes_layout_parity';
const CONNECTION_NAME = 'Rune SQLite E2E';
const INDEXED_TABLE = 'typed_indexes';
const EMPTY_TABLE = 'no_named_indexes';
const THEME_MODE = process.env.DATAZEN_E2E_THEME_MODE === 'dark' ? 'dark' : 'light';
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'datazen-table-indexes-parity-'));
const databasePath = path.join(root, 'indexes.sqlite');
const require = createRequire(import.meta.url);

interface SQLiteFixtureDatabase {
  exec(sql: string): void;
  prepare(sql: string): { all(): Array<Record<string, unknown>> };
  close(): void;
}

interface SQLiteFixtureConstructor {
  new (filename: string): SQLiteFixtureDatabase;
}

interface CellMetrics {
  text: string;
  x: number;
  y: number;
  width: number;
  height: number;
}

interface IndexMetrics {
  headers: CellMetrics[];
  rows: Array<{
    name: string;
    cells: CellMetrics[];
    columns: string[];
  }>;
  table: { x: number; y: number; width: number; height: number };
}

function createIndexesFixture(): void {
  const Database = require('better-sqlite3') as SQLiteFixtureConstructor;
  const database = new Database(databasePath);
  try {
    database.exec(`
      CREATE TABLE ${INDEXED_TABLE} (
        tenant TEXT,
        code INTEGER,
        marker TEXT,
        PRIMARY KEY (code, tenant)
      );
      CREATE UNIQUE INDEX unique_pair_idx ON ${INDEXED_TABLE} (tenant, code);
      CREATE INDEX plain_marker_idx ON ${INDEXED_TABLE} (marker);
      CREATE TABLE ${EMPTY_TABLE} (id INTEGER PRIMARY KEY, marker TEXT);
      CREATE TABLE many_indexes (item TEXT);
      INSERT INTO ${INDEXED_TABLE} VALUES ('owned', 7, 'source');
    `);
    for (let index = 0; index < 24; index += 1) {
      database.exec(
        `CREATE INDEX bulk_index_${String(index).padStart(2, '0')} ON many_indexes(item)`,
      );
    }
  } finally {
    database.close();
  }
}

async function saveConnection(readOnly: boolean): Promise<void> {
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
      readOnly,
    },
  });
}

async function disconnectConnection(): Promise<boolean> {
  await browser.execute((connectionName: string) => {
    const row = Array.from(document.querySelectorAll<HTMLElement>('[data-conn-item]')).find(
      (item) => item.getAttribute('data-conn-name') === connectionName,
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
  }, CONNECTION_NAME);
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
  if (!canDisconnect) return false;

  await browser.execute(() => {
    document
      .querySelector<HTMLButtonElement>('[data-testid="web-context-item-disconnect"]')
      ?.click();
  });
  await browser.waitUntil(
    async () =>
      browser.execute(() => document.querySelector('[data-testid="web-context-menu"]') === null),
    { timeout: 3000, interval: 100, timeoutMsg: 'Disconnect context menu did not close' },
  );
  return true;
}

async function openTableIndexes(tableName: string): Promise<void> {
  await clickNavigatorRefresh();
  await waitForTableInSidebar(tableName);
  await clickTableInSidebar(tableName);
  await switchSubTab('indexes');
}

describe('Table indexes Native/React layout parity', () => {
  let mainWindow: string | undefined;

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    createIndexesFixture();
    await invokeBackend('delete_connection', { id: CONNECTION_ID }).catch(() => {});

    const settings = await invokeBackend<Record<string, unknown>>('get_host_settings');
    const currentTheme =
      typeof settings.theme === 'object' && settings.theme !== null
        ? (settings.theme as Record<string, unknown>)
        : {};
    await invokeBackend('save_host_settings', {
      settings: {
        ...settings,
        safeMode: false,
        language: 'en',
        theme: { ...currentTheme, mode: THEME_MODE, packId: null },
      },
    });
    await saveConnection(false);
    await browser.execute(() => location.reload());
    await $('[data-testid="workspace-nav-databases"]').waitForDisplayed({ timeout: 15000 });
    expect(await clickCardConnectButton(CONNECTION_NAME)).toBe(true);
    await waitForNewQueryButton(20000);
    await openTableIndexes(INDEXED_TABLE);
    await browser.waitUntil(
      async () =>
        browser.execute(() => document.querySelectorAll('[data-index-name]').length === 3),
      { timeout: 15000, timeoutMsg: 'SQLite index list did not load three indexes' },
    );
  });

  after(async () => {
    if (mainWindow) {
      await closeExtraWindows(mainWindow).catch(() => {});
      await browser.switchToWindow(mainWindow).catch(() => {});
      await disconnectConnection().catch(() => false);
      await invokeBackend('delete_connection', { id: CONNECTION_ID }).catch(() => {});
    }
    fs.rmSync(root, { recursive: true, force: true });
  });

  it('renders the same SQLite index list, empty state, writes, and read-only gate', async () => {
    const size = await browser.getWindowSize();
    const [expectedWidth, expectedHeight] = (process.env.DATAZEN_E2E_INDEXES_SIZE ?? '960x640')
      .split('x')
      .map(Number);
    expect(size).toEqual({ width: expectedWidth, height: expectedHeight });

    const metrics = (await browser.execute(() => {
      const table = document.querySelector<HTMLElement>('[role="table"]');
      if (!table) return null;
      const cell = (element: Element): CellMetrics => {
        const rect = element.getBoundingClientRect();
        return {
          text: (element.textContent ?? '').replace(/\s+/g, ' ').trim(),
          x: rect.x,
          y: rect.y,
          width: rect.width,
          height: rect.height,
        };
      };
      const rect = table.getBoundingClientRect();
      return {
        headers: Array.from(table.querySelectorAll('[role="columnheader"]')).map(cell),
        rows: Array.from(table.querySelectorAll<HTMLElement>('[role="row"][data-index-name]')).map(
          (row) => {
            const rowCells = Array.from(row.querySelectorAll('[role="cell"]'));
            return {
              name: row.getAttribute('data-index-name') ?? '',
              cells: rowCells.map((element, index) => {
                const result = cell(element);
                if (index === 1) {
                  result.text = Array.from(element.querySelectorAll('span'))
                    .map((column) => (column.textContent ?? '').trim())
                    .join(' ');
                }
                return result;
              }),
              columns: Array.from(rowCells[1]?.querySelectorAll('span') ?? []).map((column) =>
                (column.textContent ?? '').trim(),
              ),
            };
          },
        ),
        table: { x: rect.x, y: rect.y, width: rect.width, height: rect.height },
      };
    })) as IndexMetrics | null;
    if (!metrics) throw new Error('React IndexesView table is missing');
    const screenshotDir = process.env.DATAZEN_E2E_INDEXES_SHOTS;
    if (screenshotDir) {
      fs.mkdirSync(screenshotDir, { recursive: true });
      fs.writeFileSync(
        path.join(screenshotDir, 'indexes-list-react-metrics.json'),
        JSON.stringify({ viewport: size, react: metrics }, null, 2),
      );
      await browser.saveScreenshot(path.join(screenshotDir, 'indexes-list-react.png'));
    }
    expect(metrics.headers.map((header) => header.text)).toEqual([
      'Index',
      'Columns',
      'Type',
      'Unique',
      'Primary',
      'Actions',
    ]);
    const nativeColumnWidths =
      expectedWidth === 960 ? [142.58, 206.42, 74, 72, 76, 68] : [331.67, 497.33, 74, 72, 76, 68];
    let nativeColumnX = 321;
    for (const [index, header] of metrics.headers.entries()) {
      const nativeWidth = nativeColumnWidths[index];
      if (nativeWidth === undefined) throw new Error(`Native column ${index} is missing`);
      expect(Math.abs(header.x - nativeColumnX)).toBeLessThanOrEqual(1.5);
      expect(Math.abs(header.width - nativeWidth)).toBeLessThanOrEqual(1.5);
      expect(Math.abs(header.y - 213)).toBeLessThanOrEqual(3);
      expect(Math.abs(header.height - 33)).toBeLessThanOrEqual(1);
      nativeColumnX += nativeWidth;
    }
    expect(Math.abs(metrics.table.x - 321)).toBeLessThanOrEqual(1);
    expect(
      Math.abs(metrics.table.width - (expectedWidth === 960 ? 639 : 1119)),
    ).toBeLessThanOrEqual(1);
    expect(metrics.rows.map((row) => row.name)).toEqual([
      'plain_marker_idx',
      'sqlite_autoindex_typed_indexes_1',
      'unique_pair_idx',
    ]);
    const marker = metrics.rows.find((row) => row.name === 'plain_marker_idx');
    const primary = metrics.rows.find((row) => row.name === 'sqlite_autoindex_typed_indexes_1');
    const unique = metrics.rows.find((row) => row.name === 'unique_pair_idx');
    expect(marker?.columns).toEqual(['marker']);
    expect(marker?.cells.map((cell) => cell.text)).toEqual([
      'plain_marker_idx',
      'marker',
      'btree',
      'NO',
      'NO',
      '',
    ]);
    expect(primary?.columns).toEqual(['code', 'tenant']);
    expect(primary?.cells.map((cell) => cell.text)).toEqual([
      'sqlite_autoindex_typed_indexes_1',
      'code tenant',
      'btree',
      'YES',
      'YES',
      '',
    ]);
    expect(unique?.columns).toEqual(['tenant', 'code']);
    expect(unique?.cells.map((cell) => cell.text)).toEqual([
      'unique_pair_idx',
      'tenant code',
      'btree',
      'YES',
      'NO',
      '',
    ]);
    for (const [rowIndex, row] of metrics.rows.entries()) {
      expect(row.cells).toHaveLength(metrics.headers.length);
      expect(Math.abs((row.cells[0]?.y ?? 0) - (247 + rowIndex * 34))).toBeLessThanOrEqual(3);
      expect(Math.abs((row.cells[0]?.height ?? 0) - 33)).toBeLessThanOrEqual(2);
      for (const [index, cell] of row.cells.entries()) {
        const header = metrics.headers[index];
        if (!header) throw new Error(`Native header ${index} is missing`);
        expect(Math.abs(cell.x - header.x)).toBeLessThanOrEqual(1);
        expect(Math.abs(cell.width - header.width)).toBeLessThanOrEqual(1);
      }
    }

    await openTableIndexes(EMPTY_TABLE);
    await browser.waitUntil(
      async () =>
        browser.execute(
          () =>
            document.querySelector('[data-testid="idx-edit-in-structure-empty"]') !== null &&
            document.querySelectorAll('[data-index-name]').length === 0,
        ),
      { timeout: 12000, timeoutMsg: 'React index empty state did not load' },
    );
    expect(await $('body').getText()).toContain('No indexes on this table');
    if (screenshotDir) {
      await browser.saveScreenshot(path.join(screenshotDir, 'indexes-empty-react.png'));
    }

    await openTableIndexes(INDEXED_TABLE);
    await $('[data-testid="idx-new-index"]').click();
    await $('[role="dialog"]').waitForDisplayed({ timeout: 5000 });
    await $('#idx-name').setValue('ui_created_idx');
    await browser.execute(() => {
      const labels = Array.from(document.querySelectorAll<HTMLLabelElement>('#idx-cols label'));
      const markerLabel = labels.find((label) => (label.textContent ?? '').includes('marker'));
      const tenantLabel = labels.find((label) => (label.textContent ?? '').includes('tenant'));
      markerLabel?.querySelector<HTMLInputElement>('input[type="checkbox"]')?.click();
      tenantLabel?.querySelector<HTMLInputElement>('input[type="checkbox"]')?.click();
    });
    expect(await $('[data-testid="idx-sql-preview"]').getText()).toContain('"marker", "tenant"');
    await $('button*=Create Index').click();
    await browser.waitUntil(
      async () =>
        browser.execute(
          () => document.querySelector('[data-index-name="ui_created_idx"]') !== null,
        ),
      { timeout: 12000, timeoutMsg: 'Applied SQLite index did not appear in the list' },
    );

    const Database = require('better-sqlite3') as SQLiteFixtureConstructor;
    const database = new Database(databasePath);
    try {
      expect(
        database
          .prepare('PRAGMA index_info(ui_created_idx)')
          .all()
          .map((row) => String(row.name)),
      ).toEqual(['marker', 'tenant']);
      expect(
        database.prepare(`SELECT COUNT(*) AS count FROM ${INDEXED_TABLE}`).all()[0]?.count,
      ).toBe(1);
    } finally {
      database.close();
    }

    await browser.execute((name: string) => {
      document
        .querySelector<HTMLButtonElement>(
          `[data-index-name="${name}"] [data-testid="idx-delete-index"]`,
        )
        ?.click();
    }, 'ui_created_idx');
    await $('[role="dialog"]').waitForDisplayed({ timeout: 5000 });
    const deleteDialogButtons = await $$('[role="dialog"] button');
    const cancelDelete = deleteDialogButtons[0];
    if (!cancelDelete) throw new Error('Delete confirmation cancel action is missing');
    await cancelDelete.click();
    expect(await $('[data-index-name="ui_created_idx"]').isDisplayed()).toBe(true);

    await browser.execute((name: string) => {
      document
        .querySelector<HTMLButtonElement>(
          `[data-index-name="${name}"] [data-testid="idx-delete-index"]`,
        )
        ?.click();
    }, 'ui_created_idx');
    await $('[role="dialog"]').waitForDisplayed({ timeout: 5000 });
    const confirmDialogButtons = await $$('[role="dialog"] button');
    const confirmDelete = confirmDialogButtons[confirmDialogButtons.length - 1];
    if (!confirmDelete) throw new Error('Delete confirmation action is missing');
    await confirmDelete.click();
    await browser.waitUntil(
      async () =>
        browser.execute(
          () => document.querySelector('[data-index-name="ui_created_idx"]') === null,
        ),
      { timeout: 12000, timeoutMsg: 'Confirmed SQLite index deletion did not refresh the list' },
    );
    const deletedIndexOracle = new Database(databasePath);
    try {
      expect(
        deletedIndexOracle
          .prepare(
            "SELECT name FROM sqlite_schema WHERE type = 'index' AND name = 'ui_created_idx'",
          )
          .all(),
      ).toEqual([]);
      expect(
        deletedIndexOracle.prepare(`SELECT COUNT(*) AS count FROM ${INDEXED_TABLE}`).all()[0]
          ?.count,
      ).toBe(1);
    } finally {
      deletedIndexOracle.close();
    }

    expect(await disconnectConnection()).toBe(true);
    await saveConnection(true);
    await browser.execute(() => location.reload());
    await $('[data-testid="workspace-nav-databases"]').waitForDisplayed({ timeout: 15000 });
    expect(await clickCardConnectButton(CONNECTION_NAME)).toBe(true);
    await waitForNewQueryButton(20000);
    await clickNavigatorRefresh();
    await waitForTableInSidebar(INDEXED_TABLE);
    await clickTableInSidebar(INDEXED_TABLE);
    expect(await $('[data-testid="sub-tab-indexes"]').isExisting()).toBe(false);
  });
});
