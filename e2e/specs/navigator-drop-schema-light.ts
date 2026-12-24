import fs from 'node:fs';
import path from 'node:path';
import { expect, browser, $ } from '@wdio/globals';
import {
  closeExtraWindows,
  connectConfig,
  dblclickConnByExactName,
  expandConnectedConnectionInNavigator,
  findCardByName,
  invokeBackend,
  openConnectionsWorkspace,
  parseQueryRows,
  waitForConnectionToolbar,
  executeQuery,
} from '../helpers.js';

type MenuItemGeometry = { label: string; rect: number[] };
type MenuGeometry = {
  viewport: { width: number; height: number };
  menu: number[] | null;
  drop: number[] | null;
  row: number[] | null;
  items: MenuItemGeometry[];
};
type DialogGeometry = {
  viewport: { width: number; height: number };
  dialog: number[] | null;
  header: number[] | null;
  message: number[] | null;
  footer: number[] | null;
  buttons: Array<{ label: string; rect: number[] }>;
  text: string;
};

const PREFIX = process.env.DATAZEN_R21_SCHEMA_SUFFIX || 'light19';
const TARGET_DATABASE = `rune_schema_target_${PREFIX}`;
const CANCEL_SCHEMA = `rune_schema_cancel_${PREFIX}`;
const DENIED_SCHEMA = `rune_schema_denied_${PREFIX}`;
const SUCCESS_SCHEMA = `rune_schema_success_${PREFIX}`;
const DENIED_ROLE = `rune_schema_reader_${PREFIX}`;
const THEME_MODE: 'light' | 'dark' = process.env.E2E_THEME_MODE === 'dark' ? 'dark' : 'light';
const ADMIN_ID = 'e2e_r21_drop_schema_admin';
const ADMIN_NAME = 'E2E R21 Drop Schema Admin';
const READ_ONLY_ID = 'e2e_r21_drop_schema_readonly';
const READ_ONLY_NAME = 'E2E R21 Drop Schema Read Only';
const DENIED_ID = 'e2e_r21_drop_schema_denied';
const DENIED_NAME = 'E2E R21 Drop Schema Permission Denied';
const FIXTURE_PROFILE_ID = 'e2e_r21_drop_schema_fixture_admin';
const FIXTURE_PROFILE_NAME = 'E2E R21 Disposable PostgreSQL Admin';

let mainWindow = '';
let originalSize = { width: 0, height: 0 };
let adminSessionId = '';
let targetAdminSessionId = '';
let readOnlySessionId = '';
let deniedSessionId = '';
let savedProfileIds: string[] = [];
let targetDatabaseCreated = false;
let deniedRoleCreated = false;
let fixtureDatabase = '';

function identifier(value: string): string {
  return `"${value.replaceAll('"', '""')}"`;
}

function sqlLiteral(value: string): string {
  return value.replaceAll("'", "''");
}

async function scalar(sessionId: string, sql: string, database?: string): Promise<unknown> {
  const rows = parseQueryRows(await executeQuery(sessionId, sql, database));
  return rows[0]?.[0];
}

async function schemaExists(sessionId: string, schema: string): Promise<boolean> {
  const value = await scalar(
    sessionId,
    `SELECT EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = '${sqlLiteral(schema)}')`,
    TARGET_DATABASE,
  );
  return String(value).toLowerCase() === 'true' || String(value).toLowerCase() === 't';
}

async function databaseExists(sessionId: string, database: string): Promise<boolean> {
  const value = await scalar(
    sessionId,
    `SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = '${sqlLiteral(database)}')`,
  );
  return String(value).toLowerCase() === 'true' || String(value).toLowerCase() === 't';
}

async function dropDatabaseForFixture(database: string): Promise<void> {
  if (!adminSessionId) return;
  await invokeBackend('execute_driver_command', {
    request: { dbSessionId: adminSessionId, command: 'drop_database', input: { name: database } },
  }).catch(() => undefined);
}

async function openProfile(name: string, schema: string): Promise<void> {
  await openConnectionsWorkspace(mainWindow);
  expect(await findCardByName(name)).not.toBeNull();
  expect(await dblclickConnByExactName(name)).toBe(true);
  await waitForConnectionToolbar();
  await expandConnectedConnectionInNavigator(name);
  await browser.waitUntil(
    () =>
      browser.execute(
        (database: string) =>
          Array.from(document.querySelectorAll<HTMLElement>('[data-tree-node="db"]')).some(
            (row) => row.dataset.dbName === database,
          ),
        TARGET_DATABASE,
      ),
    { timeout: 10000, timeoutMsg: `Navigator did not show database ${TARGET_DATABASE}` },
  );
  await browser.execute((database: string) => {
    const row = Array.from(document.querySelectorAll<HTMLElement>('[data-tree-node="db"]')).find(
      (candidate) => candidate.dataset.dbName === database,
    );
    if (row?.getAttribute('aria-expanded') !== 'true') row?.click();
  }, TARGET_DATABASE);
  await browser.waitUntil(
    () =>
      browser.execute(
        (schemaName: string) =>
          Array.from(document.querySelectorAll<HTMLElement>('[data-tree-node="schema"]')).some(
            (row) => row.dataset.schemaName === schemaName,
          ),
        schema,
      ),
    { timeout: 10000, timeoutMsg: `Navigator did not show schema ${schema}` },
  );
}

async function openSchemaMenu(schema: string): Promise<MenuGeometry> {
  const opened = await browser.execute((schemaName: string) => {
    const row = Array.from(
      document.querySelectorAll<HTMLElement>('[data-tree-node="schema"]'),
    ).find((candidate) => candidate.dataset.schemaName === schemaName);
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
  }, schema);
  expect(opened).toBe(true);
  await $('[data-testid="web-context-menu"]').waitForDisplayed({ timeout: 8000 });
  await $('[data-testid="web-context-item-drop-schema"]').waitForDisplayed({ timeout: 8000 });
  const geometry = await browser.execute((schemaName: string): MenuGeometry => {
    const rect = (element: Element | null) => {
      if (!element) return null;
      const bounds = element.getBoundingClientRect();
      return [bounds.x, bounds.y, bounds.width, bounds.height].map(
        (value) => Math.round(value * 10) / 10,
      );
    };
    const row = Array.from(
      document.querySelectorAll<HTMLElement>('[data-tree-node="schema"]'),
    ).find((candidate) => candidate.dataset.schemaName === schemaName);
    return {
      viewport: { width: window.innerWidth, height: window.innerHeight },
      menu: rect(document.querySelector('[data-testid="web-context-menu"]')),
      drop: rect(document.querySelector('[data-testid="web-context-item-drop-schema"]')),
      row: rect(row ?? null),
      items: Array.from(
        document.querySelectorAll<HTMLElement>('[data-testid^="web-context-item-"]'),
      ).map((element) => ({
        label: element.textContent?.replace(/\s+/g, ' ').trim() ?? '',
        rect: rect(element) ?? [],
      })),
    };
  }, schema);
  expect(geometry.viewport).toEqual({ width: 700, height: 560 });
  expect(geometry.items.at(-1)?.label).toBe('Drop Schema');
  for (const box of [geometry.menu, geometry.drop]) {
    expect(box).not.toBeNull();
    if (!box) continue;
    expect(box[0]).toBeGreaterThanOrEqual(0);
    expect(box[1]).toBeGreaterThanOrEqual(0);
    expect(box[0] + box[2]).toBeLessThanOrEqual(geometry.viewport.width);
    expect(box[1] + box[3]).toBeLessThanOrEqual(geometry.viewport.height);
  }
  const artifactDir = process.env.DATAZEN_R21_DROP_SCHEMA_ARTIFACT_DIR;
  if (artifactDir) {
    fs.mkdirSync(artifactDir, { recursive: true });
    const stage =
      schema === CANCEL_SCHEMA
        ? 'cancel'
        : schema === SUCCESS_SCHEMA
          ? 'success'
          : 'permission-denied';
    await browser.saveScreenshot(
      path.join(artifactDir, `react-drop-schema-menu-${stage}-${THEME_MODE}-700x560.png`),
    );
  }
  return geometry;
}

async function openDropDialog(schema: string, capture: boolean): Promise<DialogGeometry> {
  const menu = await openSchemaMenu(schema);
  await $('[data-testid="web-context-item-drop-schema"]').click();
  const dialog = await $('[role="dialog"]');
  await dialog.waitForDisplayed({ timeout: 8000 });
  await $('[data-testid="confirm-dialog-ok"]').waitForDisplayed({ timeout: 5000 });
  await browser.waitUntil(
    () =>
      browser.execute(() => {
        const active = document.activeElement;
        const confirm = document.querySelector<HTMLElement>('[data-testid="confirm-dialog-ok"]');
        return confirm?.closest('[role="dialog"]')?.contains(active) ?? false;
      }),
    { timeout: 5000, timeoutMsg: 'Drop Schema dialog did not receive keyboard focus' },
  );
  const geometry = await browser.execute((): DialogGeometry => {
    const rect = (element: Element | null) => {
      if (!element) return null;
      const bounds = element.getBoundingClientRect();
      return [bounds.x, bounds.y, bounds.width, bounds.height].map(
        (value) => Math.round(value * 10) / 10,
      );
    };
    const confirmButton = document.querySelector<HTMLElement>('[data-testid="confirm-dialog-ok"]');
    const dialog =
      confirmButton?.closest<HTMLElement>('[role="dialog"]') ??
      document.querySelector<HTMLElement>('[role="dialog"]');
    const footer = Array.from(dialog?.children ?? []).find((child) =>
      child.classList.contains('border-t'),
    );
    return {
      viewport: { width: window.innerWidth, height: window.innerHeight },
      dialog: rect(dialog),
      header: rect(dialog?.firstElementChild ?? null),
      message: rect(dialog?.querySelector('p') ?? null),
      footer: rect(footer ?? null),
      buttons: Array.from(
        dialog?.querySelectorAll<HTMLElement>('[data-testid^="confirm-dialog-"]') ?? [],
      ).map((button) => ({
        label: button.textContent?.replace(/\s+/g, ' ').trim() ?? '',
        rect: rect(button) ?? [],
      })),
      text: dialog?.textContent?.replace(/\s+/g, ' ').trim() ?? '',
    };
  });
  expect(geometry.viewport).toEqual({ width: 700, height: 560 });
  expect(geometry.dialog).not.toBeNull();
  if (geometry.dialog) {
    expect(geometry.dialog[0]).toBeGreaterThanOrEqual(0);
    expect(geometry.dialog[1]).toBeGreaterThanOrEqual(0);
    expect(geometry.dialog[0] + geometry.dialog[2]).toBeLessThanOrEqual(700);
    expect(geometry.dialog[1] + geometry.dialog[3]).toBeLessThanOrEqual(560);
    expect(Math.abs(geometry.dialog[0] + geometry.dialog[2] / 2 - 350)).toBeLessThan(2);
    expect(Math.abs(geometry.dialog[1] + geometry.dialog[3] / 2 - 280)).toBeLessThan(2);
  }
  expect(geometry.buttons.map((button) => button.label)).toEqual(['Cancel', 'Drop Schema']);
  expect(geometry.text).toContain(schema);
  expect(geometry.text).toContain('Drop Schema');
  if (capture) {
    const artifactDir = process.env.DATAZEN_R21_DROP_SCHEMA_ARTIFACT_DIR;
    if (artifactDir) {
      fs.mkdirSync(artifactDir, { recursive: true });
      const stage = schema === CANCEL_SCHEMA ? 'cancel' : 'success';
      await browser.saveScreenshot(
        path.join(artifactDir, `react-drop-schema-${stage}-${THEME_MODE}-700x560.png`),
      );
      fs.writeFileSync(
        path.join(artifactDir, `react-drop-schema-${stage}-${THEME_MODE}-700x560.json`),
        `${JSON.stringify({ menu, dialog: geometry }, null, 2)}\n`,
      );
    }
  }
  return geometry;
}

describe(`PostgreSQL Drop Schema ${THEME_MODE} parity`, () => {
  let mainWindow = '';
  let originalSize = { width: 0, height: 0 };

  before(async () => {
    if (!/^[a-z0-9]{1,16}$/.test(PREFIX)) throw new Error('Invalid R21 fixture suffix');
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

    const fixturePath = process.env.DATAZEN_E2E_POSTGRES_CONFIG;
    if (!fixturePath) throw new Error('R21 requires the isolated PostgreSQL config path');
    const config = JSON.parse(fs.readFileSync(fixturePath, 'utf8')) as Record<string, unknown>;
    const host = config.host;
    const port = config.port;
    const username = config.user;
    const password = config.password;
    fixtureDatabase = typeof config.database === 'string' ? config.database : '';
    if (
      host !== '127.0.0.1' ||
      typeof port !== 'number' ||
      fixtureDatabase !== 'datazen_e2e' ||
      typeof username !== 'string' ||
      typeof password !== 'string'
    ) {
      throw new Error('R21 requires the isolated loopback datazen_e2e fixture');
    }
    const fixtureProfile = {
      id: FIXTURE_PROFILE_ID,
      name: FIXTURE_PROFILE_NAME,
      databaseType: 'postgresql',
      host,
      port,
      username,
      password,
      database: fixtureDatabase,
      sslMode: 'disable',
      connectionTimeout: 8,
      maxPoolSize: 4,
      readOnly: false,
    };
    await invokeBackend('save_connection', { config: fixtureProfile });
    savedProfileIds.push(FIXTURE_PROFILE_ID);
    adminSessionId = await connectConfig(FIXTURE_PROFILE_ID);
    expect(await scalar(adminSessionId, 'SELECT marker FROM rune_e2e_fixture LIMIT 1')).toBe(
      'datazen-rune-disposable',
    );

    if (await databaseExists(adminSessionId, TARGET_DATABASE)) {
      await dropDatabaseForFixture(TARGET_DATABASE);
    }
    await invokeBackend('execute_driver_command', {
      request: {
        dbSessionId: adminSessionId,
        command: 'create_database',
        input: { name: TARGET_DATABASE },
      },
    });
    targetDatabaseCreated = true;
    await executeQuery(adminSessionId, `DROP ROLE IF EXISTS ${identifier(DENIED_ROLE)}`);
    await executeQuery(
      adminSessionId,
      `CREATE ROLE ${identifier(DENIED_ROLE)} LOGIN PASSWORD '${sqlLiteral(`r21_${PREFIX}_secret`)}'`,
    );
    deniedRoleCreated = true;
    await executeQuery(
      adminSessionId,
      `GRANT CONNECT ON DATABASE ${identifier(TARGET_DATABASE)} TO ${identifier(DENIED_ROLE)}`,
    );
    for (const schema of [CANCEL_SCHEMA, DENIED_SCHEMA, SUCCESS_SCHEMA]) {
      await executeQuery(adminSessionId, `CREATE SCHEMA ${identifier(schema)}`, TARGET_DATABASE);
      if (schema !== SUCCESS_SCHEMA) {
        await executeQuery(
          adminSessionId,
          `CREATE TABLE ${identifier(schema)}.fixture_marker(id integer PRIMARY KEY)`,
          TARGET_DATABASE,
        );
      }
    }
    await executeQuery(
      adminSessionId,
      `CREATE TABLE ${identifier(SUCCESS_SCHEMA)}.items(id integer PRIMARY KEY)`,
      TARGET_DATABASE,
    );
    await executeQuery(
      adminSessionId,
      `GRANT USAGE ON SCHEMA ${identifier(DENIED_SCHEMA)} TO ${identifier(DENIED_ROLE)}`,
      TARGET_DATABASE,
    );

    const shared = {
      databaseType: 'postgresql',
      host,
      port,
      username,
      password,
      database: TARGET_DATABASE,
      sslMode: 'disable',
      connectionTimeout: 8,
      maxPoolSize: 4,
    };
    for (const profile of [
      { ...shared, id: ADMIN_ID, name: ADMIN_NAME, readOnly: false },
      { ...shared, id: READ_ONLY_ID, name: READ_ONLY_NAME, readOnly: true },
      {
        ...shared,
        id: DENIED_ID,
        name: DENIED_NAME,
        username: DENIED_ROLE,
        password: `r21_${PREFIX}_secret`,
        readOnly: false,
      },
    ]) {
      await invokeBackend('save_connection', { config: profile });
      savedProfileIds.push(profile.id);
    }

    await browser.refresh();
    await $('[data-testid="workspace-nav-databases"]').waitForDisplayed({ timeout: 15000 });
    await openConnectionsWorkspace(mainWindow);
    await browser.setWindowSize(700, 560);
    await browser.waitUntil(
      () => browser.execute(() => window.innerWidth === 700 && window.innerHeight === 560),
      { timeout: 5000, timeoutMsg: 'React/Tauri did not reach the 700x560 viewport' },
    );
  });

  after(async () => {
    await closeExtraWindows(mainWindow).catch(() => {});
    await browser.setWindowSize(originalSize.width, originalSize.height).catch(() => {});
    for (const sessionId of [readOnlySessionId, deniedSessionId]) {
      if (sessionId) await invokeBackend('disconnect', { dbSessionId: sessionId }).catch(() => {});
    }
    if (targetAdminSessionId) {
      await invokeBackend('disconnect', { dbSessionId: targetAdminSessionId }).catch(() => {});
    }
    for (const id of savedProfileIds) {
      await invokeBackend('delete_connection', { id }).catch(() => {});
    }
    if (adminSessionId) {
      if (targetDatabaseCreated) await dropDatabaseForFixture(TARGET_DATABASE);
      if (deniedRoleCreated) {
        await executeQuery(adminSessionId, `DROP ROLE IF EXISTS ${identifier(DENIED_ROLE)}`).catch(
          () => {},
        );
      }
      await invokeBackend('disconnect', { dbSessionId: adminSessionId }).catch(() => {});
    }
  });

  it('checks read-only gating, cancel focus, permission denial, and confirmed cascade deletion', async () => {
    expect(await schemaExists(adminSessionId, CANCEL_SCHEMA)).toBe(true);
    expect(await schemaExists(adminSessionId, DENIED_SCHEMA)).toBe(true);
    expect(await schemaExists(adminSessionId, SUCCESS_SCHEMA)).toBe(true);

    await openProfile(READ_ONLY_NAME, CANCEL_SCHEMA);
    readOnlySessionId = await connectConfig(READ_ONLY_ID);
    await browser.execute((schemaName: string) => {
      const row = Array.from(
        document.querySelectorAll<HTMLElement>('[data-tree-node="schema"]'),
      ).find((candidate) => candidate.dataset.schemaName === schemaName);
      if (!row) throw new Error('Read-only schema row not found');
      const bounds = row.getBoundingClientRect();
      row.dispatchEvent(
        new MouseEvent('contextmenu', {
          bubbles: true,
          cancelable: true,
          clientX: bounds.left + bounds.width / 2,
          clientY: bounds.top + bounds.height / 2,
        }),
      );
    }, CANCEL_SCHEMA);
    await $('[data-testid="web-context-menu"]').waitForDisplayed({ timeout: 8000 });
    expect(await $('[data-testid="web-context-item-drop-schema"]').isExisting()).toBe(false);
    await browser.keys('Escape');
    await browser.waitUntil(
      async () => !(await $('[data-testid="web-context-menu"]').isExisting()),
      { timeout: 5000, timeoutMsg: 'Read-only schema context menu did not close' },
    );

    await openProfile(ADMIN_NAME, CANCEL_SCHEMA);
    targetAdminSessionId = await connectConfig(ADMIN_ID);
    const cancelGeometry = await openDropDialog(CANCEL_SCHEMA, true);
    await browser.keys('Escape');
    await browser.waitUntil(
      async () => !(await $('[data-testid="confirm-dialog-ok"]').isExisting()),
      { timeout: 5000, timeoutMsg: 'Escape did not cancel Drop Schema' },
    );
    const focusAfterCancel = await browser.execute(() => {
      const active = document.activeElement instanceof HTMLElement ? document.activeElement : null;
      return (
        active?.dataset.schemaName ??
        active?.closest<HTMLElement>('[data-schema-name]')?.dataset.schemaName ??
        null
      );
    });
    expect(focusAfterCancel).toBe(CANCEL_SCHEMA);
    expect(await schemaExists(adminSessionId, CANCEL_SCHEMA)).toBe(true);
    expect(cancelGeometry.buttons.map((button) => button.label)).toEqual(['Cancel', 'Drop Schema']);

    await openProfile(DENIED_NAME, DENIED_SCHEMA);
    deniedSessionId = await connectConfig(DENIED_ID);
    await openDropDialog(DENIED_SCHEMA, false);
    await $('[data-testid="confirm-dialog-ok"]').click();
    await browser.waitUntil(
      () => browser.execute(() => document.body.innerText.toLowerCase().includes('must be owner')),
      { timeout: 10000, timeoutMsg: 'Permission failure was not shown in React/Tauri' },
    );
    expect(await schemaExists(adminSessionId, DENIED_SCHEMA)).toBe(true);
    const failureClose = $('[data-testid="result-message-ok"]');
    await failureClose.waitForDisplayed({ timeout: 5000 });
    await failureClose.click();
    await browser.waitUntil(async () => !(await failureClose.isExisting()), {
      timeout: 5000,
      timeoutMsg: 'Permission failure message did not close',
    });

    await openProfile(ADMIN_NAME, SUCCESS_SCHEMA);
    await openDropDialog(SUCCESS_SCHEMA, true);
    await $('[data-testid="confirm-dialog-ok"]').click();
    await browser.waitUntil(
      () => schemaExists(adminSessionId, SUCCESS_SCHEMA).then((exists) => !exists),
      {
        timeout: 12000,
        timeoutMsg: 'Confirmed Drop Schema did not remove the target schema',
      },
    );
    expect(await scalar(adminSessionId, 'SELECT marker FROM rune_e2e_fixture LIMIT 1')).toBe(
      'datazen-rune-disposable',
    );
    await browser.waitUntil(
      () =>
        browser.execute(
          (schemaName: string) =>
            !Array.from(document.querySelectorAll<HTMLElement>('[data-tree-node="schema"]')).some(
              (row) => row.dataset.schemaName === schemaName,
            ),
          SUCCESS_SCHEMA,
        ),
      { timeout: 10000, timeoutMsg: 'Dropped schema remained in the React navigator' },
    );
  });
});
