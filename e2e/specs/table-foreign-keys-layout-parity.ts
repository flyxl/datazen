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
  switchSubTab,
  waitForNewQueryButton,
  waitForTableInSidebar,
} from '../helpers.js';

const CONNECTION_ID = 'e2e_table_foreign_keys_layout_parity';
const CONNECTION_NAME = 'Rune SQLite FK E2E';
const FK_TABLE = 'child_fk';
const EMPTY_TABLE = 'no_fks';
const THEME_MODE = process.env.DATAZEN_E2E_THEME_MODE === 'dark' ? 'dark' : 'light';
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'datazen-table-fk-parity-'));
const databasePath = path.join(root, 'foreign-keys.sqlite');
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

interface ForeignKeyMetrics {
  table: { x: number; y: number; width: number; height: number };
  summary: { x: number; y: number; width: number; height: number };
  headers: CellMetrics[];
  rows: Array<{ cells: CellMetrics[]; localColumns: string[]; targetColumns: string[] }>;
}

function createForeignKeysFixture(): void {
  const Database = require('better-sqlite3') as SQLiteFixtureConstructor;
  const database = new Database(databasePath);
  try {
    database.exec(`
      CREATE TABLE parent_fk (
        tenant TEXT NOT NULL,
        code INTEGER NOT NULL,
        PRIMARY KEY (code, tenant)
      );
      CREATE TABLE ${FK_TABLE} (
        local_tenant TEXT,
        local_code INTEGER,
        FOREIGN KEY (local_code, local_tenant)
          REFERENCES parent_fk (code, tenant)
          ON UPDATE CASCADE
          ON DELETE SET NULL
      );
      CREATE TABLE ${EMPTY_TABLE} (id INTEGER PRIMARY KEY, unique_code TEXT UNIQUE);
      INSERT INTO parent_fk VALUES ('owned', 7);
      INSERT INTO ${FK_TABLE} VALUES ('owned', 7);
      INSERT INTO ${EMPTY_TABLE} VALUES (1, 'not-a-foreign-key');
    `);
  } finally {
    database.close();
  }
}

function snapshotForeignKeysFixture(): string {
  const Database = require('better-sqlite3') as SQLiteFixtureConstructor;
  const database = new Database(databasePath);
  try {
    return JSON.stringify({
      schema: database
        .prepare(
          "SELECT name, sql FROM sqlite_schema WHERE type IN ('table', 'index') AND name NOT LIKE 'sqlite_%' ORDER BY name",
        )
        .all(),
      parentRows: database.prepare('SELECT * FROM parent_fk ORDER BY tenant, code').all(),
      foreignKeys: database.prepare('PRAGMA foreign_key_list(child_fk)').all(),
      childRows: database.prepare('SELECT * FROM child_fk ORDER BY local_tenant, local_code').all(),
      emptyRows: database.prepare('SELECT * FROM no_fks ORDER BY id').all(),
    });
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

async function disconnectConnection(): Promise<void> {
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
  await browser.waitUntil(
    async () =>
      browser.execute(
        () => document.querySelector('[data-testid="web-context-item-disconnect"]') !== null,
      ),
    { timeout: 3000, interval: 100, timeoutMsg: 'Disconnect menu item did not appear' },
  );
  await browser.execute(() => {
    document
      .querySelector<HTMLButtonElement>('[data-testid="web-context-item-disconnect"]')
      ?.click();
  });
  await browser.waitUntil(
    async () =>
      browser.execute(() => document.querySelector('[data-testid="web-context-menu"]') === null),
    { timeout: 3000, timeoutMsg: 'Disconnect context menu did not close' },
  );
}

async function openTableForeignKeys(tableName: string): Promise<void> {
  await clickNavigatorRefresh();
  await waitForTableInSidebar(tableName);
  await clickTableInSidebar(tableName);
  await switchSubTab('foreignKeys');
}

describe('Table foreign keys Native/React layout parity', () => {
  let mainWindow: string | undefined;
  let fixtureBefore = '';

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    createForeignKeysFixture();
    fixtureBefore = snapshotForeignKeysFixture();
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
    await openTableForeignKeys(FK_TABLE);
    await browser.waitUntil(
      async () =>
        browser.execute(
          () =>
            document.querySelectorAll(
              '[data-testid="foreign-keys-table"] [role="row"][data-fk-name]',
            ).length === 1,
        ),
      { timeout: 15000, timeoutMsg: 'React foreign key list did not load' },
    );
  });

  after(async () => {
    if (mainWindow) {
      await closeExtraWindows(mainWindow).catch(() => {});
      await browser.switchToWindow(mainWindow).catch(() => {});
      await disconnectConnection().catch(() => {});
      await invokeBackend('delete_connection', { id: CONNECTION_ID }).catch(() => {});
    }
    fs.rmSync(root, { recursive: true, force: true });
  });

  it('renders the Native column mapping and rule layout, empty state, and read-only gate', async () => {
    const size = await browser.getWindowSize();
    const [expectedWidth, expectedHeight] = (process.env.DATAZEN_E2E_FK_SIZE ?? '960x640')
      .split('x')
      .map(Number);
    expect(size).toEqual({ width: expectedWidth, height: expectedHeight });

    const metrics = (await browser.execute(() => {
      const table = document.querySelector<HTMLElement>('[data-testid="foreign-keys-table"]');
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
      const rect = (element: Element) => {
        const bounds = element.getBoundingClientRect();
        return { x: bounds.x, y: bounds.y, width: bounds.width, height: bounds.height };
      };
      return {
        table: rect(table),
        summary: rect(table.parentElement?.previousElementSibling ?? table),
        headers: Array.from(table.querySelectorAll('[role="columnheader"]')).map(cell),
        rows: Array.from(table.querySelectorAll<HTMLElement>('[role="row"][data-fk-name]')).map(
          (row) => {
            const cells = Array.from(row.querySelectorAll<HTMLElement>('[role="cell"]'));
            return {
              cells: cells.map(cell),
              localColumns: (cells[1]?.textContent ?? '').split(/,\s*/).filter(Boolean),
              targetColumns: (cells[3]?.textContent ?? '').split(/,\s*/).filter(Boolean),
            };
          },
        ),
      };
    })) as ForeignKeyMetrics | null;
    if (!metrics) throw new Error('React ForeignKeysView table is missing');
    const screenshotDir = process.env.DATAZEN_E2E_FK_SHOTS;
    if (screenshotDir) {
      fs.mkdirSync(screenshotDir, { recursive: true });
      fs.writeFileSync(
        path.join(screenshotDir, 'foreign-keys-list-react-metrics.json'),
        JSON.stringify({ viewport: size, react: metrics }, null, 2),
      );
      await browser.saveScreenshot(path.join(screenshotDir, 'foreign-keys-list-react.png'));
    }
    expect(metrics.headers.map((header) => header.text)).toEqual([
      'Constraint',
      'Column',
      'Ref Table',
      'Ref Column',
      'ON UPDATE',
      'ON DELETE',
    ]);
    const nativeColumnWidths =
      expectedWidth === 960
        ? [96.8, 118.6, 111.4, 118.6, 96.8, 96.8]
        : [167.4, 210.4, 196.1, 210.4, 167.4, 167.4];
    const nativeColumnPositions =
      expectedWidth === 960
        ? [321, 417.8, 536.4, 647.8, 766.4, 863.2]
        : [321, 488.4, 698.8, 894.8, 1105.3, 1272.6];
    expect(Math.abs(metrics.summary.x - 321)).toBeLessThanOrEqual(1);
    expect(Math.abs(metrics.summary.y - 173)).toBeLessThanOrEqual(1);
    expect(
      Math.abs(metrics.summary.width - (expectedWidth === 960 ? 639 : 1119)),
    ).toBeLessThanOrEqual(1);
    expect(Math.abs(metrics.summary.height - 40)).toBeLessThanOrEqual(1);
    expect(Math.abs(metrics.table.x - 321)).toBeLessThanOrEqual(1);
    expect(Math.abs(metrics.table.y - 213)).toBeLessThanOrEqual(1);
    expect(
      Math.abs(metrics.table.width - (expectedWidth === 960 ? 639 : 1119)),
    ).toBeLessThanOrEqual(1);
    expect(Math.abs(metrics.table.height - 68)).toBeLessThanOrEqual(1);
    for (const [index, header] of metrics.headers.entries()) {
      const nativeX = nativeColumnPositions[index];
      const nativeWidth = nativeColumnWidths[index];
      if (nativeX === undefined || nativeWidth === undefined) {
        throw new Error(`Native foreign key column ${index} is missing`);
      }
      expect(Math.abs(header.x - nativeX)).toBeLessThanOrEqual(1.5);
      expect(Math.abs(header.width - nativeWidth)).toBeLessThanOrEqual(1.5);
      expect(Math.abs(header.y - 213)).toBeLessThanOrEqual(1);
      expect(Math.abs(header.height - 33)).toBeLessThanOrEqual(1);
    }
    expect(metrics.rows).toHaveLength(1);
    expect(metrics.rows[0]?.localColumns).toEqual(['local_code', 'local_tenant']);
    expect(metrics.rows[0]?.cells[2]?.text).toBe('parent_fk');
    expect(metrics.rows[0]?.targetColumns).toEqual(['code', 'tenant']);
    expect(metrics.rows[0]?.cells[4]?.text).toBe('CASCADE');
    expect(metrics.rows[0]?.cells[5]?.text).toBe('SET NULL');
    for (const [index, cell] of (metrics.rows[0]?.cells ?? []).entries()) {
      const nativeX = nativeColumnPositions[index];
      const nativeWidth = nativeColumnWidths[index];
      if (nativeX === undefined || nativeWidth === undefined) {
        throw new Error(`Native foreign key cell ${index} is missing`);
      }
      expect(Math.abs(cell.x - nativeX)).toBeLessThanOrEqual(1.5);
      expect(Math.abs(cell.width - nativeWidth)).toBeLessThanOrEqual(1.5);
      expect(Math.abs(cell.y - 247)).toBeLessThanOrEqual(1);
      expect(Math.abs(cell.height - 33)).toBeLessThanOrEqual(1);
    }

    await openTableForeignKeys(EMPTY_TABLE);
    await browser.waitUntil(
      async () =>
        browser.execute(
          () => document.querySelector('[data-testid="foreign-keys-empty"]') !== null,
        ),
      { timeout: 12000, timeoutMsg: 'React foreign key empty state did not load' },
    );
    expect(await $('body').getText()).toContain('No foreign keys on this table');
    const emptyRect = (await browser.execute(() => {
      const empty = document.querySelector<HTMLElement>('[data-testid="foreign-keys-empty"]');
      if (!empty) return null;
      const rect = empty.getBoundingClientRect();
      return { x: rect.x, y: rect.y, width: rect.width, height: rect.height };
    })) as { x: number; y: number; width: number; height: number } | null;
    if (!emptyRect) throw new Error('React foreign key empty state is missing');
    expect(Math.abs(emptyRect.x - 321)).toBeLessThanOrEqual(1);
    expect(Math.abs(emptyRect.y - 173)).toBeLessThanOrEqual(1);
    expect(Math.abs(emptyRect.width - (expectedWidth === 960 ? 639 : 1119))).toBeLessThanOrEqual(1);
    expect(Math.abs(emptyRect.height - 88)).toBeLessThanOrEqual(1);
    if (screenshotDir) {
      await browser.saveScreenshot(path.join(screenshotDir, 'foreign-keys-empty-react.png'));
    }

    expect(
      await browser.execute(() => document.querySelector('[data-testid="sub-tab-data"]') !== null),
    ).toBe(true);
    await disconnectConnection();
    await saveConnection(true);
    await browser.execute(() => location.reload());
    await $('[data-testid="workspace-nav-databases"]').waitForDisplayed({ timeout: 15000 });
    expect(await clickCardConnectButton(CONNECTION_NAME)).toBe(true);
    await waitForNewQueryButton(20000);
    await clickNavigatorRefresh();
    await waitForTableInSidebar(FK_TABLE);
    await clickTableInSidebar(FK_TABLE);
    expect(await $('[data-testid="sub-tab-foreignKeys"]').isExisting()).toBe(false);
    expect(snapshotForeignKeysFixture()).toBe(fixtureBefore);
  });
});
