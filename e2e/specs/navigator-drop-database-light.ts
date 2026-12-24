import fs from 'node:fs';
import path from 'node:path';
import { expect, browser, $ } from '@wdio/globals';
import {
  closeExtraWindows,
  connectConfig,
  dblclickConnByExactName,
  executeSQLChecked,
  executeQuery,
  expandConnectedConnectionInNavigator,
  findCardByName,
  invokeBackend,
  openConnectionsWorkspace,
  openQueryTab,
  parseQueryRows,
  waitForConnectionToolbar,
} from '../helpers.js';

type SavedConnection = Record<string, unknown> & {
  id?: string;
  name?: string;
  database?: string;
};

type MenuGeometry = {
  viewport: { width: number; height: number };
  menu: number[] | null;
  drop: number[] | null;
  row: number[] | null;
  focusedDatabase: string | null;
  items: Array<{ label: string; rect: number[] }>;
};

type DialogGeometry = {
  viewport: { width: number; height: number };
  dialog: number[] | null;
  header: number[] | null;
  message: number[] | null;
  footer: number[] | null;
  buttons: Array<{ label: string; rect: number[] }>;
  text: string;
  activeElement: { tag: string; database: string | null; testId: string | null } | null;
};

const ADMIN_ID = 'e2e_r20_drop_database_admin';
const ADMIN_NAME = 'E2E R20 Drop Database';
const SUCCESS_ID = 'e2e_r20_drop_database_success';
const SUCCESS_NAME = 'E2E R20 Drop Database Success';
const READ_ONLY_ID = 'e2e_r20_drop_database_readonly';
const READ_ONLY_NAME = 'E2E R20 Drop Database Read Only';
const DENIED_ID = 'e2e_r20_drop_database_denied';
const DENIED_NAME = 'E2E R20 Drop Database Permission Denied';
const PREFIX = `rune_r20_${process.env.DATAZEN_R20_DROP_SUFFIX || Date.now().toString(36)}`;
const THEME_MODE: 'light' | 'dark' = process.env.E2E_THEME_MODE === 'dark' ? 'dark' : 'light';
const CANCEL_DB = `${PREFIX}_cancel`;
const DENIED_DB = `${PREFIX}_denied`;
const SUCCESS_DB = `${PREFIX}_success`;
const DENIED_ROLE = `${PREFIX}_reader`;
const DENIED_PASSWORD = `test_${Math.random().toString(36).slice(2, 14)}`;

let mainWindow = '';
let originalSize = { width: 0, height: 0 };
let adminSessionId = '';
let readOnlySessionId = '';
let cancelledSessionId = '';
let deniedSessionId = '';
let successSessionId = '';
let savedProfileIds: string[] = [];
let databasesCreated: string[] = [];
let roleCreated = false;

function identifier(value: string): string {
  return `"${value.replaceAll('"', '""')}"`;
}

function sqlLiteral(value: string): string {
  return value.replaceAll("'", "''");
}

async function databaseExists(name: string): Promise<boolean> {
  const result = await executeQuery(
    adminSessionId,
    `SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = '${sqlLiteral(name)}')`,
  );
  const value = parseQueryRows(result)[0]?.[0];
  return String(value).toLowerCase() === 'true' || String(value).toLowerCase() === 't';
}

async function dropDatabaseForFixture(name: string): Promise<void> {
  await invokeBackend('execute_driver_command', {
    request: { dbSessionId: adminSessionId, command: 'drop_database', input: { name } },
  }).catch(() => undefined);
}

async function openProfile(name: string, database: string): Promise<void> {
  await openConnectionsWorkspace(mainWindow);
  expect(await findCardByName(name)).not.toBeNull();
  expect(await dblclickConnByExactName(name)).toBe(true);
  await waitForConnectionToolbar();
  await expandConnectedConnectionInNavigator(name);
  await browser.waitUntil(
    () =>
      browser.execute(
        (db: string) =>
          Array.from(document.querySelectorAll<HTMLElement>('[data-tree-node="db"]')).some(
            (row) => row.dataset.dbName === db,
          ),
        database,
      ),
    { timeout: 10000, timeoutMsg: `Navigator did not show database ${database}` },
  );
}

async function openDropMenu(database: string): Promise<MenuGeometry> {
  const opened = await browser.execute((db: string) => {
    const row = Array.from(document.querySelectorAll<HTMLElement>('[data-tree-node="db"]')).find(
      (candidate) => candidate.dataset.dbName === db,
    );
    if (!row) return false;
    row.focus();
    const bounds = row.getBoundingClientRect();
    row.dispatchEvent(
      new MouseEvent('contextmenu', {
        bubbles: true,
        cancelable: true,
        clientX: bounds.left + bounds.width / 2,
        clientY: bounds.top + bounds.height / 2,
      }),
    );
    return true;
  }, database);
  expect(opened).toBe(true);
  await $('[data-testid="web-context-menu"]').waitForDisplayed({ timeout: 8000 });
  await $('[data-testid="web-context-item-drop-database"]').waitForDisplayed({ timeout: 8000 });
  const geometry = await browser.execute((db: string): MenuGeometry => {
    const rect = (element: Element | null) => {
      if (!element) return null;
      const bounds = element.getBoundingClientRect();
      return [bounds.x, bounds.y, bounds.width, bounds.height].map(
        (value) => Math.round(value * 10) / 10,
      );
    };
    const row = Array.from(document.querySelectorAll<HTMLElement>('[data-tree-node="db"]')).find(
      (candidate) => candidate.dataset.dbName === db,
    );
    return {
      viewport: { width: window.innerWidth, height: window.innerHeight },
      menu: rect(document.querySelector('[data-testid="web-context-menu"]')),
      drop: rect(document.querySelector('[data-testid="web-context-item-drop-database"]')),
      row: rect(row ?? null),
      items: Array.from(
        document.querySelectorAll<HTMLElement>('[data-testid^="web-context-item-"]'),
      ).map((element) => ({
        label: element.textContent?.replace(/\s+/g, ' ').trim() ?? '',
        rect: rect(element) ?? [],
      })),
      focusedDatabase:
        document.activeElement?.getAttribute('data-db-name') ??
        document.activeElement?.closest<HTMLElement>('[data-db-name]')?.dataset.dbName ??
        null,
    };
  }, database);
  expect(geometry.viewport).toEqual({ width: 700, height: 560 });
  expect(geometry.items.map((item) => item.label)).toEqual([
    'Refresh',
    'New Query',
    'Query History',
    'Execute SQL File',
    'Copy Database Name',
    'View ER Diagram',
    'New Table',
    'Create Schema',
    'Data Transfer',
    'Compare Schema',
    'Compare Data',
    'Backup Database',
    'Restore Database',
    'Close Database Connection',
    'Drop Database',
  ]);
  expect(geometry.items.at(-1)?.label).toBe('Drop Database');
  for (const box of [geometry.menu, geometry.drop]) {
    expect(box).not.toBeNull();
    if (!box) continue;
    expect(box[0]).toBeGreaterThanOrEqual(0);
    expect(box[1]).toBeGreaterThanOrEqual(0);
    expect(box[0] + box[2]).toBeLessThanOrEqual(geometry.viewport.width);
    expect(box[1] + box[3]).toBeLessThanOrEqual(geometry.viewport.height);
  }
  const artifactDir = process.env.DATAZEN_R20_DROP_DATABASE_ARTIFACT_DIR;
  if (artifactDir) {
    fs.mkdirSync(artifactDir, { recursive: true });
    fs.writeFileSync(
      path.join(artifactDir, `react-drop-database-menu-${THEME_MODE}-700x560.json`),
      `${JSON.stringify(geometry, null, 2)}\n`,
    );
    await browser.saveScreenshot(
      path.join(artifactDir, `react-drop-database-menu-${THEME_MODE}-700x560.png`),
    );
  }
  return geometry;
}

async function clickDropAndCapture(database: string, stage: string): Promise<DialogGeometry> {
  const menu = await openDropMenu(database);
  await $('[data-testid="web-context-item-drop-database"]').click();
  const dialog = await $('[role="dialog"]');
  await dialog.waitForDisplayed({ timeout: 8000 });
  await $('[data-testid="confirm-dialog-ok"]').waitForDisplayed({ timeout: 5000 });
  await browser.waitUntil(
    () =>
      browser.execute(() => {
        const active = document.activeElement;
        return document.querySelector('[role="dialog"]')?.contains(active) ?? false;
      }),
    { timeout: 5000, timeoutMsg: 'Drop Database dialog did not receive keyboard focus' },
  );
  const layout = await browser.execute((): DialogGeometry => {
    const rect = (element: Element | null) => {
      if (!element) return null;
      const bounds = element.getBoundingClientRect();
      return [bounds.x, bounds.y, bounds.width, bounds.height].map(
        (value) => Math.round(value * 10) / 10,
      );
    };
    const dialog = document.querySelector<HTMLElement>('[role="dialog"]');
    const footer = Array.from(dialog?.children ?? []).find((child) =>
      child.classList.contains('border-t'),
    );
    return {
      viewport: { width: window.innerWidth, height: window.innerHeight },
      dialog: rect(dialog),
      header: rect(dialog?.firstElementChild ?? null),
      message: rect(dialog?.querySelector('p') ?? null),
      footer: rect(footer ?? null),
      buttons: Array.from(dialog?.querySelectorAll<HTMLButtonElement>('button') ?? [])
        .filter((button) => button.dataset.testid?.startsWith('confirm-dialog-'))
        .map((button) => ({
          label: button.textContent?.replace(/\s+/g, ' ').trim() ?? '',
          rect: rect(button) ?? [],
        })),
      text: dialog?.textContent?.replace(/\s+/g, ' ').trim() ?? '',
      activeElement:
        document.activeElement instanceof HTMLElement
          ? {
              tag: document.activeElement.tagName,
              database:
                document.activeElement.dataset.dbName ??
                document.activeElement.closest<HTMLElement>('[data-db-name]')?.dataset.dbName ??
                null,
              testId: document.activeElement.dataset.testid ?? null,
            }
          : null,
    };
  });
  expect(layout.viewport).toEqual({ width: 700, height: 560 });
  expect(layout.dialog).not.toBeNull();
  if (layout.dialog) {
    expect(layout.dialog[0]).toBeGreaterThanOrEqual(0);
    expect(layout.dialog[1]).toBeGreaterThanOrEqual(0);
    expect(layout.dialog[0] + layout.dialog[2]).toBeLessThanOrEqual(700);
    expect(layout.dialog[1] + layout.dialog[3]).toBeLessThanOrEqual(560);
    expect(Math.abs(layout.dialog[0] + layout.dialog[2] / 2 - 350)).toBeLessThan(2);
    expect(Math.abs(layout.dialog[1] + layout.dialog[3] / 2 - 280)).toBeLessThan(2);
  }
  expect(layout.buttons.map((button) => button.label)).toEqual(['Cancel', 'Drop Database']);
  expect(layout.text).toContain(database);
  expect(layout.text).toContain('Drop Database');

  const artifactDir = process.env.DATAZEN_R20_DROP_DATABASE_ARTIFACT_DIR;
  if (artifactDir && stage === 'cancel') {
    fs.mkdirSync(artifactDir, { recursive: true });
    await browser.saveScreenshot(
      path.join(artifactDir, `react-drop-database-confirm-${THEME_MODE}-700x560.png`),
    );
    fs.writeFileSync(
      path.join(artifactDir, `react-drop-database-confirm-${THEME_MODE}-700x560.json`),
      `${JSON.stringify({ menu, dialog: layout }, null, 2)}\n`,
    );
  }
  return layout;
}

async function clickReadOnlyDatabase(database: string): Promise<void> {
  const opened = await browser.execute((db: string) => {
    const row = Array.from(document.querySelectorAll<HTMLElement>('[data-tree-node="db"]')).find(
      (candidate) => candidate.dataset.dbName === db,
    );
    if (!row) return false;
    const bounds = row.getBoundingClientRect();
    row.dispatchEvent(
      new MouseEvent('contextmenu', {
        bubbles: true,
        cancelable: true,
        clientX: bounds.left + bounds.width / 2,
        clientY: bounds.top + bounds.height / 2,
      }),
    );
    return true;
  }, database);
  expect(opened).toBe(true);
  await $('[data-testid="web-context-menu"]').waitForDisplayed({ timeout: 8000 });
  expect(await $('[data-testid="web-context-item-drop-database"]').isExisting()).toBe(false);
  await browser.execute(() =>
    document.body.dispatchEvent(new MouseEvent('mousedown', { bubbles: true })),
  );
  await browser.waitUntil(async () => !(await $('[data-testid="web-context-menu"]').isExisting()), {
    timeout: 3000,
    timeoutMsg: 'Read-only database menu did not close',
  });
}

describe(`PostgreSQL Drop Database ${THEME_MODE} parity`, () => {
  before(async () => {
    mainWindow = await browser.getWindowHandle();
    await closeExtraWindows(mainWindow);
    originalSize = await browser.getWindowSize();
    const settings = await invokeBackend<Record<string, unknown>>('get_host_settings');
    const theme =
      typeof settings.theme === 'object' && settings.theme !== null
        ? (settings.theme as Record<string, unknown>)
        : {};
    await invokeBackend('save_host_settings', {
      settings: {
        ...settings,
        language: 'en',
        safeMode: false,
        theme: { ...theme, mode: THEME_MODE, packId: null },
      },
    });

    const saved = await invokeBackend<SavedConnection[]>('get_connections');
    const base = saved.find((connection) => connection.id === 'conn_e2e_pg');
    if (!base?.database) throw new Error('The disposable PostgreSQL worker DB is unavailable');
    adminSessionId = await connectConfig('conn_e2e_pg');

    for (const database of [CANCEL_DB, DENIED_DB, SUCCESS_DB]) {
      await invokeBackend('execute_driver_command', {
        request: {
          dbSessionId: adminSessionId,
          command: 'create_database',
          input: { name: database },
        },
      });
      databasesCreated.push(database);
    }
    await executeQuery(
      adminSessionId,
      `CREATE ROLE ${identifier(DENIED_ROLE)} LOGIN PASSWORD '${sqlLiteral(DENIED_PASSWORD)}'`,
    );
    roleCreated = true;
    await executeQuery(
      adminSessionId,
      `REVOKE CONNECT ON DATABASE ${identifier(DENIED_DB)} FROM PUBLIC`,
    );
    await executeQuery(
      adminSessionId,
      `GRANT CONNECT ON DATABASE ${identifier(DENIED_DB)} TO ${identifier(DENIED_ROLE)}`,
    );

    const host = '127.0.0.1';
    const port = Number(process.env.E2E_PG_PORT || process.env.PG_PORT) || 5432;
    const username = process.env.E2E_PG_USER || process.env.PG_USER || 'postgres';
    const password = process.env.E2E_PG_PASSWORD || process.env.PG_PASSWORD || '';
    const shared = {
      databaseType: 'postgresql',
      host,
      port,
      username,
      password,
      sslMode: 'disable',
      connectionTimeout: 8,
      maxPoolSize: 4,
    };
    const profiles = [
      { ...shared, id: ADMIN_ID, name: ADMIN_NAME, database: CANCEL_DB, readOnly: false },
      { ...shared, id: SUCCESS_ID, name: SUCCESS_NAME, database: SUCCESS_DB, readOnly: false },
      { ...shared, id: READ_ONLY_ID, name: READ_ONLY_NAME, database: CANCEL_DB, readOnly: true },
      {
        ...shared,
        id: DENIED_ID,
        name: DENIED_NAME,
        database: DENIED_DB,
        username: DENIED_ROLE,
        password: DENIED_PASSWORD,
        readOnly: false,
      },
    ];
    for (const profile of profiles) {
      await invokeBackend('save_connection', { config: profile });
      savedProfileIds.push(profile.id);
    }
    const nativeConfigPath = process.env.DATAZEN_R20_NATIVE_CONFIG_PATH;
    if (nativeConfigPath) {
      const psql = (process.env.PATH ?? '')
        .split(path.delimiter)
        .map((directory) => path.join(directory, 'psql'))
        .find((candidate) => fs.existsSync(candidate));
      if (!psql) throw new Error('PostgreSQL psql client is unavailable for Native parity replay');
      fs.writeFileSync(
        nativeConfigPath,
        `${JSON.stringify({
          host: '127.0.0.1',
          port,
          database: process.env.E2E_PG_DB || 'datazen_e2e',
          user: username,
          password,
          client: psql,
        })}\n`,
        { mode: 0o600 },
      );
      fs.chmodSync(nativeConfigPath, 0o600);
    }

    await browser.refresh();
    await $('[data-testid="workspace-nav-databases"]').waitForDisplayed({ timeout: 15000 });
    await openConnectionsWorkspace(mainWindow);
    originalSize = await browser.getWindowSize();
    await browser.setWindowSize(700, 560);
    await browser.waitUntil(
      () => browser.execute(() => window.innerWidth === 700 && window.innerHeight === 560),
      { timeout: 5000, timeoutMsg: 'React/Tauri did not reach the 700x560 viewport' },
    );
  });

  after(async () => {
    try {
      await closeExtraWindows(mainWindow);
    } catch {
      /* The E2E window may already be closed after a failed setup. */
    }
    try {
      if (await $('[data-testid="result-message-ok"]').isExisting()) {
        await $('[data-testid="result-message-ok"]').click();
      }
    } catch {
      /* A failure dialog may already have been dismissed. */
    }
    try {
      await browser.setWindowSize(originalSize.width, originalSize.height);
    } catch {
      /* The isolated WebDriver process may already have closed. */
    }
    for (const sessionId of [
      readOnlySessionId,
      cancelledSessionId,
      deniedSessionId,
      successSessionId,
    ]) {
      if (sessionId) await invokeBackend('disconnect', { dbSessionId: sessionId }).catch(() => {});
    }
    for (const id of savedProfileIds) {
      await invokeBackend('delete_connection', { id }).catch(() => {});
    }
    if (adminSessionId) {
      for (const database of databasesCreated) await dropDatabaseForFixture(database);
      if (roleCreated) {
        await executeQuery(adminSessionId, `DROP ROLE IF EXISTS ${identifier(DENIED_ROLE)}`).catch(
          () => {},
        );
      }
      await invokeBackend('disconnect', { dbSessionId: adminSessionId }).catch(() => {});
    }
  });

  it('checks read-only, cancellation focus, permission denial, and real database deletion', async () => {
    expect(await databaseExists(CANCEL_DB)).toBe(true);
    expect(await databaseExists(DENIED_DB)).toBe(true);
    expect(await databaseExists(SUCCESS_DB)).toBe(true);

    await openProfile(READ_ONLY_NAME, CANCEL_DB);
    readOnlySessionId = await connectConfig(READ_ONLY_ID);
    await clickReadOnlyDatabase(CANCEL_DB);
    expect(await databaseExists(CANCEL_DB)).toBe(true);

    await openProfile(ADMIN_NAME, CANCEL_DB);
    cancelledSessionId = await connectConfig(ADMIN_ID);
    await clickDropAndCapture(CANCEL_DB, 'cancel');
    await browser.keys('Escape');
    await browser.waitUntil(
      async () => !(await $('[data-testid="confirm-dialog-ok"]').isExisting()),
      { timeout: 5000, timeoutMsg: 'Escape did not cancel Drop Database' },
    );
    const focusAfterCancel = await browser.execute(() => ({
      tag: document.activeElement instanceof HTMLElement ? document.activeElement.tagName : null,
      database:
        document.activeElement?.getAttribute('data-db-name') ??
        document.activeElement?.closest<HTMLElement>('[data-db-name]')?.dataset.dbName ??
        null,
      testId:
        document.activeElement instanceof HTMLElement
          ? (document.activeElement.dataset.testid ?? null)
          : null,
    }));
    if (focusAfterCancel.database !== CANCEL_DB) {
      throw new Error(`Drop Database Escape focus mismatch: ${JSON.stringify(focusAfterCancel)}`);
    }
    expect(await databaseExists(CANCEL_DB)).toBe(true);

    await openProfile(DENIED_NAME, DENIED_DB);
    deniedSessionId = await connectConfig(DENIED_ID);
    await clickDropAndCapture(DENIED_DB, 'denied');
    await $('[data-testid="confirm-dialog-ok"]').click();
    const resultDialog = await $('[data-testid="result-message-ok"]');
    await resultDialog.waitForDisplayed({ timeout: 10000 });
    const errorText = await $('[role="dialog"]').getText();
    const lowerError = errorText.toLowerCase();
    expect(lowerError).toContain(DENIED_DB.toLowerCase());
    expect(lowerError.includes('permission') || lowerError.includes('owner')).toBe(true);
    expect(await databaseExists(DENIED_DB)).toBe(true);
    await resultDialog.click();
    await browser.waitUntil(
      async () => !(await $('[data-testid="result-message-ok"]').isExisting()),
      { timeout: 5000, timeoutMsg: 'Permission failure message did not close' },
    );

    await openProfile(SUCCESS_NAME, SUCCESS_DB);
    successSessionId = await connectConfig(SUCCESS_ID);
    await clickDropAndCapture(SUCCESS_DB, 'success');
    await $('[data-testid="confirm-dialog-ok"]').click();
    await browser.waitUntil(() => databaseExists(SUCCESS_DB).then((exists) => !exists), {
      timeout: 12000,
      timeoutMsg: 'Confirmed Drop Database did not remove the isolated PostgreSQL database',
    });
    await browser.waitUntil(
      () =>
        browser.execute(
          (db: string) =>
            !Array.from(document.querySelectorAll<HTMLElement>('[data-tree-node="db"]')).some(
              (row) => row.dataset.dbName === db,
            ),
          SUCCESS_DB,
        ),
      { timeout: 10000, timeoutMsg: 'Dropped database remained in the React navigator' },
    );
    await browser.waitUntil(
      () =>
        browser.execute(() =>
          Array.from(document.querySelectorAll<HTMLElement>('[data-tree-node="db"]')).some(
            (row) => row.dataset.dbName === 'postgres',
          ),
        ),
      { timeout: 10000, timeoutMsg: 'The React navigator did not select a live fallback database' },
    );
    await openQueryTab();
    await executeSQLChecked('SELECT current_database()');
    await browser.waitUntil(
      () =>
        browser.execute(
          () =>
            document
              .querySelector('[data-testid="result-grid-scroll"]')
              ?.textContent?.includes('postgres') ?? false,
        ),
      { timeout: 10000, timeoutMsg: 'React query did not run on the recovered postgres session' },
    );
  });
});
