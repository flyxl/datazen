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
  waitForNewQueryButton,
  waitForTableInSidebar,
  switchSubTab,
} from '../helpers.js';

const CONNECTION_ID = 'e2e_table_columns_layout_parity';
const CONNECTION_NAME = 'Rune SQLite E2E';
const TABLE_NAME = 'bound_columns_fixture';
const THEME_MODE = process.env.DATAZEN_E2E_THEME_MODE === 'dark' ? 'dark' : 'light';
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'datazen-table-columns-parity-'));
const databasePath = path.join(root, 'columns.sqlite');
const require = createRequire(import.meta.url);

interface SQLiteFixtureDatabase {
  exec(sql: string): void;
  prepare(sql: string): { all(): Array<Record<string, unknown>> };
  close(): void;
}

interface SQLiteFixtureConstructor {
  new (filename: string): SQLiteFixtureDatabase;
}

interface ColumnCell {
  text: string;
  x: number;
  width: number;
  y: number;
  height: number;
  hasOverflow: boolean;
}

interface StructureMetrics {
  headers: ColumnCell[];
  rows: Array<{ name: string; cells: ColumnCell[] }>;
  table: { x: number; y: number; width: number; height: number };
  title: { x: number; y: number; width: number; height: number };
  summary: { x: number; y: number; width: number; height: number; text: string };
  structureTabActive: boolean;
  structureTabIndicatorActive: boolean;
  subTabs: Array<{
    text: string;
    x: number;
    y: number;
    width: number;
    height: number;
    pressed: boolean;
    classes: string;
    indicatorClasses: string;
    visibility: string;
    opacity: string;
  }>;
}

function createColumnsFixture(): void {
  const Database = require('better-sqlite3') as SQLiteFixtureConstructor;
  const database = new Database(databasePath);
  try {
    database.exec(`
      CREATE TABLE ${TABLE_NAME} (
        tenant TEXT NOT NULL,
        unique_name TEXT UNIQUE,
        object_code INTEGER DEFAULT 17,
        note TEXT DEFAULT 'draft default',
        PRIMARY KEY (object_code, tenant)
      );
      CREATE TABLE bound_columns_decoy (decoy_only INTEGER PRIMARY KEY);
      INSERT INTO ${TABLE_NAME} VALUES ('a', 'unique', 7, NULL);
    `);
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

async function disconnectConnection(name: string): Promise<boolean> {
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
  }, name);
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

describe('Table columns Native/React layout parity', () => {
  let mainWindow: string | undefined;

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    createColumnsFixture();
    await invokeBackend('delete_connection', { id: CONNECTION_ID }).catch(() => {});

    const settings = await invokeBackend<Record<string, unknown>>('get_host_settings');
    const currentTheme =
      typeof settings.theme === 'object' && settings.theme !== null
        ? (settings.theme as Record<string, unknown>)
        : {};
    await invokeBackend('save_host_settings', {
      settings: {
        ...settings,
        language: 'en',
        theme: { ...currentTheme, mode: THEME_MODE, packId: null },
      },
    });
    await saveConnection(false);
    await browser.execute(() => location.reload());
    await $('[data-testid="workspace-nav-databases"]').waitForDisplayed({ timeout: 15000 });
    expect(await clickCardConnectButton(CONNECTION_NAME)).toBe(true);
    await waitForNewQueryButton(20000);

    await clickNavigatorRefresh();
    await waitForTableInSidebar(TABLE_NAME);
    await clickTableInSidebar(TABLE_NAME);
    await switchSubTab('structure');
    await browser.waitUntil(
      async () =>
        browser.execute(() => document.querySelectorAll('[data-struct-col]').length === 4),
      { timeout: 15000, timeoutMsg: 'SQLite table structure did not load four columns' },
    );
  });

  after(async () => {
    if (mainWindow) {
      await closeExtraWindows(mainWindow).catch(() => {});
      await browser.switchToWindow(mainWindow).catch(() => {});
      await disconnectConnection(CONNECTION_NAME).catch(() => false);
      await invokeBackend('delete_connection', { id: CONNECTION_ID }).catch(() => {});
    }
    fs.rmSync(root, { recursive: true, force: true });
  });

  it('renders the shared SQLite structure fixture at the pinned window size', async () => {
    const size = await browser.getWindowSize();
    const [expectedWidth, expectedHeight] = (
      process.env.DATAZEN_E2E_TABLE_COLUMNS_SIZE ?? '960x640'
    )
      .split('x')
      .map(Number);
    expect(size).toEqual({ width: expectedWidth, height: expectedHeight });

    const values = (await browser.execute(() => {
      const table = document.querySelector('[data-struct-col]')?.closest('[role="table"]');
      const title = document.querySelector('[data-testid="structure-view-header"]');
      const summary = document.querySelector('[data-testid="structure-view-summary"]');
      if (!table || !title || !summary) return null;
      const cell = (element: Element): ColumnCell => {
        const rect = element.getBoundingClientRect();
        const content =
          (element.firstElementChild as HTMLElement | null) ?? (element as HTMLElement);
        return {
          text: (element.textContent ?? '').trim(),
          x: rect.x,
          width: rect.width,
          y: rect.y,
          height: rect.height,
          hasOverflow: content.scrollWidth > content.clientWidth + 1,
        };
      };
      const rect = table.getBoundingClientRect();
      const titleRect = title.getBoundingClientRect();
      const summaryRect = summary.getBoundingClientRect();
      return {
        headers: Array.from(table.querySelectorAll('[role="columnheader"]')).map(cell),
        rows: Array.from(table.querySelectorAll<HTMLElement>('[role="row"][data-struct-col]')).map(
          (row) => ({
            name: row.getAttribute('data-struct-col') ?? '',
            cells: Array.from(row.querySelectorAll('[role="cell"]')).map(cell),
          }),
        ),
        table: { x: rect.x, y: rect.y, width: rect.width, height: rect.height },
        title: {
          x: titleRect.x,
          y: titleRect.y,
          width: titleRect.width,
          height: titleRect.height,
        },
        summary: {
          x: summaryRect.x,
          y: summaryRect.y,
          width: summaryRect.width,
          height: summaryRect.height,
          text: (summary.textContent ?? '').replace(/\s+/g, ' ').trim(),
        },
        structureTabActive: Array.from(
          document.querySelectorAll<HTMLButtonElement>('[data-testid="sub-tab-structure"]'),
        ).some((tab) => {
          const tabRect = tab.getBoundingClientRect();
          return (
            tabRect.width > 0 && tabRect.height > 0 && tab.getAttribute('aria-pressed') === 'true'
          );
        }),
        structureTabIndicatorActive: Array.from(
          document.querySelectorAll<HTMLButtonElement>('[data-testid="sub-tab-structure"]'),
        ).some((tab) => {
          const tabRect = tab.getBoundingClientRect();
          const indicator = tab.querySelector('span');
          return (
            tabRect.width > 0 &&
            tabRect.height > 0 &&
            tab.getAttribute('aria-pressed') === 'true' &&
            indicator?.classList.contains('opacity-100') === true
          );
        }),
        subTabs: Array.from(
          document.querySelectorAll<HTMLButtonElement>('[data-testid^="sub-tab-"]'),
        ).map((tab) => {
          const tabRect = tab.getBoundingClientRect();
          const indicator = tab.querySelector('span');
          const style = getComputedStyle(tab);
          return {
            text: (tab.textContent ?? '').trim(),
            x: tabRect.x,
            y: tabRect.y,
            width: tabRect.width,
            height: tabRect.height,
            pressed: tab.getAttribute('aria-pressed') === 'true',
            classes: tab.className,
            indicatorClasses: indicator?.className ?? '',
            visibility: style.visibility,
            opacity: style.opacity,
          };
        }),
      };
    })) as StructureMetrics | null;
    if (!values) throw new Error('React StructureView table is missing');
    expect(values.structureTabActive).toBe(true);
    expect(values.structureTabIndicatorActive).toBe(true);
    expect(values.subTabs.filter((tab) => tab.pressed).map((tab) => tab.text)).toContain(
      'Structure',
    );
    expect(values.subTabs.filter((tab) => tab.pressed).map((tab) => tab.text)).not.toContain(
      'Data',
    );
    for (const summaryValue of [
      '4 fields',
      '2 primary keys',
      '1 unique indexes',
      '2 indexes',
      '0 foreign keys',
    ]) {
      expect(values.summary.text).toContain(summaryValue);
    }

    expect(values.headers.map((header) => header.text)).toEqual([
      'Name',
      'Type',
      'Nullable',
      'Default',
      'PK',
      'Comment',
    ]);
    expect(values.rows.map((row) => row.name)).toEqual([
      'tenant',
      'unique_name',
      'object_code',
      'note',
    ]);
    expect(values.rows[0]?.cells.map((cell) => cell.text)).toEqual([
      'tenant',
      'TEXT',
      'NO',
      '—',
      'PK',
      '',
    ]);
    expect(values.rows[1]?.cells.map((cell) => cell.text)).toEqual([
      'unique_name',
      'TEXT',
      'YES',
      '—',
      'UQ',
      '',
    ]);
    expect(values.rows[2]?.cells.map((cell) => cell.text)).toEqual([
      'object_code',
      'INTEGER',
      'YES',
      '17',
      'PK',
      '',
    ]);
    expect(values.rows[3]?.cells.map((cell) => cell.text)).toEqual([
      'note',
      'TEXT',
      'YES',
      "'draft default'",
      '',
      '',
    ]);
    expect(values.headers.map((header) => header.x)).toEqual(
      [...values.headers.map((header) => header.x)].sort((left, right) => left - right),
    );
    const nativeGeometry =
      expectedWidth === 960
        ? {
            x: [321, 461.95, 544.44, 638.44, 756, 872],
            width: [140.95, 82.48, 94, 117.56, 116, 88],
            titleY: 173,
            titleHeight: 44,
            columnsY: 217,
            summaryY: 562,
          }
        : {
            x: [321, 646.11, 820.67, 914.67, 1179.56, 1295.56],
            width: [325.11, 174.56, 94, 264.89, 116, 144.44],
            titleY: 173,
            titleHeight: 44,
            columnsY: 217,
            summaryY: 822,
          };
    console.info(
      `[layout] ${expectedWidth}x${expectedHeight}: ${JSON.stringify(
        values.headers.map(({ text, x, width }) => ({ text, x, width })),
      )}`,
    );
    for (const [index, header] of values.headers.entries()) {
      expect(Math.abs(header.x - (nativeGeometry.x[index] ?? 0))).toBeLessThanOrEqual(5);
      expect(Math.abs(header.width - (nativeGeometry.width[index] ?? 0))).toBeLessThanOrEqual(5);
    }
    expect(Math.abs(values.title.y - nativeGeometry.titleY)).toBeLessThanOrEqual(2);
    expect(Math.abs(values.title.height - nativeGeometry.titleHeight)).toBeLessThanOrEqual(2);
    expect(Math.abs(values.table.y - nativeGeometry.columnsY)).toBeLessThanOrEqual(2);
    expect(Math.abs(values.summary.y - nativeGeometry.summaryY)).toBeLessThanOrEqual(2);
    for (const row of values.rows) {
      expect(row.cells).toHaveLength(values.headers.length);
      expect(row.cells.map((cell) => cell.x)).toEqual(values.headers.map((header) => header.x));
      expect(row.cells.map((cell) => cell.width)).toEqual(
        values.headers.map((header) => header.width),
      );
      expect(row.cells.every((cell) => cell.height >= 33 && cell.height <= 34)).toBe(true);
    }
    expect(values.rows[3]?.cells[3]?.hasOverflow).toBe(false);

    const screenshotDir = process.env.DATAZEN_E2E_TABLE_COLUMNS_SHOTS;
    if (screenshotDir) {
      fs.mkdirSync(screenshotDir, { recursive: true });
      fs.writeFileSync(
        path.join(screenshotDir, 'table-columns-structure-react-metrics.json'),
        JSON.stringify(
          {
            viewport: size,
            nativeGeometry,
            react: values,
          },
          null,
          2,
        ),
      );
      await browser.pause(350);
      await browser.saveScreenshot(path.join(screenshotDir, 'table-columns-structure-react.png'));
    }

    await $('[data-testid="struct-edit-structure"]').click();
    await $('[data-testid="struct-editor-title"]').waitForDisplayed({ timeout: 8000 });
    await $('[data-testid="struct-editor-add-column"]').click();
    const draftInputs = await $$('input[placeholder="column_name"]');
    const draftInputCount = await draftInputs.length;
    const draftInput = draftInputs[draftInputCount - 1];
    if (!draftInput) throw new Error('Structure editor did not add a column draft');
    await draftInput.setValue('cancel_only');
    await $('[data-testid="struct-editor-back"]').click();
    await $('[data-testid="struct-edit-structure"]').waitForDisplayed({ timeout: 8000 });

    const fixture = require('better-sqlite3') as SQLiteFixtureConstructor;
    const database = new fixture(databasePath);
    try {
      const columnNames = database
        .prepare(`PRAGMA table_info(${TABLE_NAME})`)
        .all()
        .map((column) => String(column.name));
      expect(columnNames).not.toContain('cancel_only');
    } finally {
      database.close();
    }

    await $('[data-testid="struct-edit-structure"]').click();
    await $('[data-testid="struct-editor-title"]').waitForDisplayed({ timeout: 8000 });
    await $('[data-testid="struct-editor-add-column"]').click();
    const editableNames = await $$('input[placeholder="column_name"]');
    const editableName = editableNames[editableNames.length - 1];
    if (!editableName) throw new Error('Structure editor did not add a column draft');
    await editableName.setValue('applied_from_react');
    await $('[data-testid="struct-editor-execute"]').click();
    await browser.waitUntil(
      async () =>
        !(await $('[data-testid="struct-editor-title"]')
          .isDisplayed()
          .catch(() => false)),
      { timeout: 15000, timeoutMsg: 'Applying the React column draft did not return to Structure' },
    );

    const appliedDatabase = new fixture(databasePath);
    try {
      const columns = appliedDatabase.prepare(`PRAGMA table_info(${TABLE_NAME})`).all();
      expect(columns.map((column) => String(column.name))).toContain('applied_from_react');
      expect(columns.find((column) => column.name === 'applied_from_react')?.type).toBe('TEXT');
      expect(
        appliedDatabase.prepare(`SELECT COUNT(*) AS count FROM ${TABLE_NAME}`).all()[0]?.count,
      ).toBe(1);
      expect(appliedDatabase.prepare('PRAGMA table_info(bound_columns_decoy)').all().length).toBe(
        1,
      );
    } finally {
      appliedDatabase.close();
    }
    await browser.waitUntil(
      async () =>
        browser.execute(
          () =>
            document.querySelector('[data-struct-col="applied_from_react"]') !== null &&
            document.querySelectorAll('[data-struct-col]').length === 5,
        ),
      { timeout: 15000, timeoutMsg: 'The applied React column was not refreshed in StructureView' },
    );

    expect(await disconnectConnection(CONNECTION_NAME)).toBe(true);
    await saveConnection(true);
    await browser.execute(() => location.reload());
    await $('[data-testid="workspace-nav-databases"]').waitForDisplayed({ timeout: 15000 });
    expect(await clickCardConnectButton(CONNECTION_NAME)).toBe(true);
    await waitForNewQueryButton(20000);
    await clickNavigatorRefresh();
    await waitForTableInSidebar(TABLE_NAME);
    await clickTableInSidebar(TABLE_NAME);
    await switchSubTab('structure');
    await browser.waitUntil(
      async () =>
        browser.execute(() => document.querySelectorAll('[data-struct-col]').length === 5),
      { timeout: 15000, timeoutMsg: 'Read-only SQLite table structure did not load' },
    );
    expect(await $('[data-struct-col="applied_from_react"]').isDisplayed()).toBe(true);
    expect(await $('[data-testid="struct-edit-structure"]').isExisting()).toBe(false);
  });
});
