import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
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
  executeQuery,
  waitForConnectionToolbar,
} from '../helpers.js';

type Rect = [number, number, number, number];
type MenuGeometry = {
  viewport: { width: number; height: number };
  menu: Rect | null;
  drop: Rect | null;
  row: Rect | null;
  entries: string[];
};
type DialogGeometry = {
  viewport: { width: number; height: number };
  dialog: Rect | null;
  message: Rect | null;
  footer: Rect | null;
  buttons: Array<{ label: string; rect: Rect }>;
  text: string;
};
type RelationKind = 'table' | 'view';

const PREFIX = process.env.DATAZEN_R22_RELATION_SUFFIX || 'light19';
const THEME = process.env.E2E_THEME_MODE || 'light';
if (THEME !== 'light' && THEME !== 'dark') {
  throw new Error(`Unsupported R22 theme: ${THEME}`);
}
const TARGET_DATABASE = `rune_relation_target_${PREFIX}`;
const TARGET_SCHEMA = `rune_relation_${PREFIX}`;
const CANCEL_TABLE = `cancel_table_${PREFIX}`;
const DENIED_TABLE = `denied_table_${PREFIX}`;
const SUCCESS_TABLE = `dropped_table_${PREFIX}`;
const CANCEL_VIEW = `cancel_view_${PREFIX}`;
const SUCCESS_VIEW = `dropped_view_${PREFIX}`;
const SUCCESS_MATERIALIZED_VIEW = `dropped_mv_${PREFIX}`;
const DENIED_ROLE = `rune_relation_reader_${PREFIX}`;
const CANCEL_ROW_COUNT = 2;
const FIXTURE_PROFILE_ID = 'e2e_r22_disposable_postgres_admin';
const FIXTURE_PROFILE_NAME = 'E2E R22 Disposable PostgreSQL Admin';
const ADMIN_ID = 'e2e_r22_drop_relation_admin';
const ADMIN_NAME = 'E2E R22 Drop Relation Admin';
const READ_ONLY_ID = 'e2e_r22_drop_relation_readonly';
const READ_ONLY_NAME = 'E2E R22 Drop Relation Read Only';
const DENIED_ID = 'e2e_r22_drop_relation_denied';
const DENIED_NAME = 'E2E R22 Drop Relation Permission Denied';
const REACT_TABLE_MENU = [
  'Open Table',
  'Open Structure',
  'Generate SQL',
  'New Query',
  'Copy Name',
  'Copy DDL',
  'Export Data',
  '|',
  'Truncate',
  'Drop',
];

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

async function relationCount(
  sessionId: string,
  relation: string,
  database = TARGET_DATABASE,
): Promise<number> {
  const value = await scalar(
    sessionId,
    `SELECT COUNT(*) FROM pg_catalog.pg_class c ` +
      `JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace ` +
      `WHERE n.nspname = '${sqlLiteral(TARGET_SCHEMA)}' ` +
      `AND c.relname = '${sqlLiteral(relation)}'`,
    database,
  );
  return Number(value);
}

async function tableRowCount(sessionId: string, table: string): Promise<number> {
  const value = await scalar(
    sessionId,
    `SELECT COUNT(*) FROM ${identifier(TARGET_SCHEMA)}.${identifier(table)}`,
    TARGET_DATABASE,
  );
  return Number(value);
}

async function openProfile(name: string, relation: string, kind: RelationKind): Promise<void> {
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
        (schema: string) =>
          Array.from(document.querySelectorAll<HTMLElement>('[data-tree-node="schema"]')).some(
            (row) => row.dataset.schemaName === schema,
          ),
        TARGET_SCHEMA,
      ),
    { timeout: 10000, timeoutMsg: `Navigator did not show schema ${TARGET_SCHEMA}` },
  );
  await browser.execute((schema: string) => {
    const row = Array.from(
      document.querySelectorAll<HTMLElement>('[data-tree-node="schema"]'),
    ).find((candidate) => candidate.dataset.schemaName === schema);
    if (row?.getAttribute('aria-expanded') !== 'true') row?.click();
  }, TARGET_SCHEMA);
  const category = kind === 'table' ? 'tables' : 'views';
  await browser.waitUntil(
    () =>
      browser.execute(
        (cat: string) =>
          Array.from(document.querySelectorAll<HTMLElement>('[data-tree-node="category"]')).some(
            (row) => row.dataset.catId === cat,
          ),
        category,
      ),
    { timeout: 10000, timeoutMsg: `Navigator did not show the ${category} category` },
  );
  await browser.execute((cat: string) => {
    const row = Array.from(
      document.querySelectorAll<HTMLElement>('[data-tree-node="category"]'),
    ).find((candidate) => candidate.dataset.catId === cat);
    if (row?.getAttribute('aria-expanded') !== 'true') row?.click();
  }, category);
  const node = kind === 'table' ? 'table' : 'view';
  await browser.waitUntil(
    () =>
      browser.execute(
        (args: { node: string; relation: string; schema: string }) =>
          Array.from(
            document.querySelectorAll<HTMLElement>('[data-testid="schema-tree-node"]'),
          ).some(
            (row) =>
              row.dataset.treeNode === args.node &&
              row.dataset.itemName === args.relation &&
              row.dataset.objectSchema === args.schema,
          ),
        { node, relation, schema: TARGET_SCHEMA },
      ),
    { timeout: 10000, timeoutMsg: `Navigator did not show relation ${relation}` },
  );
}

async function openRelationMenu(
  relation: string,
  kind: RelationKind,
  itemId: 'drop' | 'drop-view',
  expectDrop = true,
): Promise<MenuGeometry> {
  const node = kind === 'table' ? 'table' : 'view';
  const opened = await browser.execute(
    (args: { node: string; relation: string; schema: string }) => {
      const row = Array.from(
        document.querySelectorAll<HTMLElement>('[data-testid="schema-tree-node"]'),
      ).find(
        (candidate) =>
          candidate.dataset.treeNode === args.node &&
          candidate.dataset.itemName === args.relation &&
          candidate.dataset.objectSchema === args.schema,
      );
      if (!row) return false;
      row.focus();
      const bounds = row.getBoundingClientRect();
      row.dispatchEvent(
        new MouseEvent('contextmenu', {
          bubbles: true,
          cancelable: true,
          button: 2,
          clientX: bounds.left + bounds.width / 2,
          clientY: bounds.top + bounds.height / 2,
        }),
      );
      return true;
    },
    { node, relation, schema: TARGET_SCHEMA },
  );
  expect(opened).toBe(true);
  await $('[data-testid="web-context-menu"]').waitForDisplayed({ timeout: 8000 });
  if (expectDrop) {
    await $(`[data-testid="web-context-item-${itemId}"]`).waitForDisplayed({ timeout: 8000 });
  }
  const geometry = await browser.execute(
    (args: { node: string; relation: string; schema: string; itemId: string }): MenuGeometry => {
      const rect = (element: Element | null): Rect | null => {
        if (!element) return null;
        const box = element.getBoundingClientRect();
        return [box.x, box.y, box.width, box.height].map(
          (value) => Math.round(value * 10) / 10,
        ) as Rect;
      };
      const row = Array.from(
        document.querySelectorAll<HTMLElement>('[data-testid="schema-tree-node"]'),
      ).find(
        (candidate) =>
          candidate.dataset.treeNode === args.node &&
          candidate.dataset.itemName === args.relation &&
          candidate.dataset.objectSchema === args.schema,
      );
      const menu = document.querySelector<HTMLElement>('[data-testid="web-context-menu"]');
      return {
        viewport: { width: innerWidth, height: innerHeight },
        menu: rect(menu),
        drop: rect(document.querySelector(`[data-testid="web-context-item-${args.itemId}"]`)),
        row: rect(row ?? null),
        entries: Array.from(
          menu?.querySelectorAll<HTMLElement>('[role="menuitem"], [role="separator"]') ?? [],
        ).map((entry) =>
          entry.getAttribute('role') === 'separator'
            ? '|'
            : (entry.textContent ?? '').replace(/\s+/g, ' ').trim(),
        ),
      };
    },
    { node, relation, schema: TARGET_SCHEMA, itemId },
  );
  expect(geometry.viewport).toEqual({ width: 700, height: 560 });
  expect(geometry.menu).not.toBeNull();
  for (const bounds of expectDrop ? [geometry.drop] : []) {
    expect(bounds).not.toBeNull();
  }
  for (const bounds of [geometry.menu, ...(expectDrop ? [geometry.drop] : [])]) {
    if (!bounds) continue;
    expect(bounds[0]).toBeGreaterThanOrEqual(0);
    expect(bounds[1]).toBeGreaterThanOrEqual(0);
    expect(bounds[0] + bounds[2]).toBeLessThanOrEqual(700);
    expect(bounds[1] + bounds[3]).toBeLessThanOrEqual(560);
  }
  return geometry;
}

async function openDropDialog(
  relation: string,
  kind: RelationKind,
  itemId: 'drop' | 'drop-view',
  capture: boolean,
): Promise<{ menu: MenuGeometry; dialog: DialogGeometry }> {
  const menu = await openRelationMenu(relation, kind, itemId);
  await $(`[data-testid="web-context-item-${itemId}"]`).click();
  await $('[data-testid="confirm-dialog-ok"]').waitForDisplayed({ timeout: 8000 });
  await browser.waitUntil(
    () =>
      browser.execute(() => {
        const confirm = document.querySelector<HTMLElement>('[data-testid="confirm-dialog-ok"]');
        const dialog = confirm?.closest<HTMLElement>('[role="dialog"]');
        return dialog?.contains(document.activeElement) ?? false;
      }),
    { timeout: 5000, timeoutMsg: 'Drop confirmation did not receive keyboard focus' },
  );
  const geometry = await browser.execute((): DialogGeometry => {
    const rect = (element: Element | null): Rect | null => {
      if (!element) return null;
      const box = element.getBoundingClientRect();
      return [box.x, box.y, box.width, box.height].map(
        (value) => Math.round(value * 10) / 10,
      ) as Rect;
    };
    const confirm = document.querySelector<HTMLElement>('[data-testid="confirm-dialog-ok"]');
    const dialog = confirm?.closest<HTMLElement>('[role="dialog"]') ?? null;
    const footer = Array.from(dialog?.children ?? []).find((child) =>
      child.classList.contains('border-t'),
    );
    return {
      viewport: { width: innerWidth, height: innerHeight },
      dialog: rect(dialog),
      message: rect(dialog?.querySelector('p') ?? null),
      footer: rect(footer ?? null),
      buttons: Array.from(
        dialog?.querySelectorAll<HTMLElement>('[data-testid^="confirm-dialog-"]') ?? [],
      ).map((button) => ({
        label: button.textContent?.replace(/\s+/g, ' ').trim() ?? '',
        rect: rect(button) ?? [0, 0, 0, 0],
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
  expect(geometry.buttons.map((button) => button.label)).toEqual([
    'Cancel',
    itemId === 'drop' ? 'Drop' : 'Drop View',
  ]);
  expect(geometry.text).toContain(relation);
  if (capture) {
    const artifactDir = process.env.DATAZEN_R22_DROP_RELATION_ARTIFACT_DIR;
    if (artifactDir) {
      fs.mkdirSync(artifactDir, { recursive: true });
      await browser.saveScreenshot(
        path.join(artifactDir, `react-drop-relation-confirm-${THEME}-700x560.png`),
      );
      fs.writeFileSync(
        path.join(artifactDir, `react-drop-relation-confirm-${THEME}-700x560.json`),
        `${JSON.stringify({ menu, dialog: geometry }, null, 2)}\n`,
      );
    }
  }
  return { menu, dialog: geometry };
}

let mainWindow = '';
let originalSize = { width: 0, height: 0 };
let fixtureSessionId = '';
let savedProfileIds: string[] = [];
let fixtureDatabase = '';
let fixturePsql = '';
let fixtureHost = '';
let fixturePort = 0;
let fixtureUser = '';
let fixturePassword: string | null = null;

function cleanIsolatedPostgresObjects(): { databaseCount: 0; roleCount: 0 } {
  const password = fixturePassword;
  if (!fixturePsql || !fixtureHost || !fixturePort || !fixtureUser || password === null) {
    throw new Error('R22 isolated PostgreSQL cleanup was not initialized');
  }
  const args = [
    '-X',
    '-qAt',
    '-w',
    '-h',
    fixtureHost,
    '-p',
    String(fixturePort),
    '-U',
    fixtureUser,
    '-d',
    fixtureDatabase,
    '-v',
    'ON_ERROR_STOP=1',
  ];
  const env = { ...process.env, PGPASSWORD: password };
  const runPsql = (sql: string): string =>
    execFileSync(fixturePsql, [...args, '-c', sql], { env, encoding: 'utf8' });
  try {
    runPsql(`DROP DATABASE IF EXISTS ${identifier(TARGET_DATABASE)} WITH (FORCE)`);
    const databaseCount = runPsql(
      `SELECT COUNT(*) FROM pg_database WHERE datname = '${sqlLiteral(TARGET_DATABASE)}'`,
    ).trim();
    if (databaseCount !== '0') throw new Error('target database remains');
    runPsql(`DROP ROLE IF EXISTS ${identifier(DENIED_ROLE)}`);
    const roleCount = runPsql(
      `SELECT COUNT(*) FROM pg_roles WHERE rolname = '${sqlLiteral(DENIED_ROLE)}'`,
    ).trim();
    if (roleCount !== '0') throw new Error('target role remains');
    return { databaseCount: 0, roleCount: 0 };
  } catch {
    throw new Error('Failed to clean the isolated R22 PostgreSQL database and role');
  }
}

describe(`PostgreSQL Drop Relation ${THEME} parity`, () => {
  before(async () => {
    if (!/^[a-z0-9]{1,16}$/.test(PREFIX)) throw new Error('Invalid R22 fixture suffix');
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
        theme: { ...theme, mode: THEME, packId: null },
      },
    });

    const fixturePath = process.env.DATAZEN_E2E_POSTGRES_CONFIG;
    if (!fixturePath) throw new Error('R22 requires the isolated PostgreSQL config path');
    const config = JSON.parse(fs.readFileSync(fixturePath, 'utf8')) as Record<string, unknown>;
    const host = config.host;
    const port = config.port;
    const username = config.user;
    const password = config.password;
    const client = config.client;
    fixtureDatabase = typeof config.database === 'string' ? config.database : '';
    if (
      host !== '127.0.0.1' ||
      typeof port !== 'number' ||
      fixtureDatabase !== 'datazen_e2e' ||
      typeof username !== 'string' ||
      typeof password !== 'string' ||
      typeof client !== 'string' ||
      !path.isAbsolute(client)
    ) {
      throw new Error('R22 requires the isolated loopback datazen_e2e fixture');
    }
    fixtureHost = host;
    fixturePort = port;
    fixtureUser = username;
    fixturePassword = password;
    fixturePsql = client;
    await invokeBackend('save_connection', {
      config: {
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
      },
    });
    savedProfileIds.push(FIXTURE_PROFILE_ID);
    fixtureSessionId = await connectConfig(FIXTURE_PROFILE_ID);
    expect(await scalar(fixtureSessionId, 'SELECT marker FROM rune_e2e_fixture LIMIT 1')).toBe(
      'datazen-rune-disposable',
    );

    cleanIsolatedPostgresObjects();
    await invokeBackend('execute_driver_command', {
      request: {
        dbSessionId: fixtureSessionId,
        command: 'create_database',
        input: { name: TARGET_DATABASE },
      },
    });
    await scalar(
      fixtureSessionId,
      `CREATE ROLE ${identifier(DENIED_ROLE)} LOGIN PASSWORD '${sqlLiteral(`r22_${PREFIX}_secret`)}'`,
    );
    await scalar(
      fixtureSessionId,
      `GRANT CONNECT ON DATABASE ${identifier(TARGET_DATABASE)} TO ${identifier(DENIED_ROLE)}`,
    );
    await scalar(fixtureSessionId, `CREATE SCHEMA ${identifier(TARGET_SCHEMA)}`, TARGET_DATABASE);
    for (const table of [CANCEL_TABLE, DENIED_TABLE, SUCCESS_TABLE]) {
      await scalar(
        fixtureSessionId,
        `CREATE TABLE ${identifier(TARGET_SCHEMA)}.${identifier(table)}(id integer PRIMARY KEY)`,
        TARGET_DATABASE,
      );
    }
    for (const table of [CANCEL_TABLE, DENIED_TABLE]) {
      await scalar(
        fixtureSessionId,
        `INSERT INTO ${identifier(TARGET_SCHEMA)}.${identifier(table)} VALUES (1), (2)`,
        TARGET_DATABASE,
      );
    }
    await scalar(
      fixtureSessionId,
      `CREATE VIEW ${identifier(TARGET_SCHEMA)}.${identifier(CANCEL_VIEW)} AS SELECT 1 AS id`,
      TARGET_DATABASE,
    );
    await scalar(
      fixtureSessionId,
      `CREATE VIEW ${identifier(TARGET_SCHEMA)}.${identifier(SUCCESS_VIEW)} AS SELECT 2 AS id`,
      TARGET_DATABASE,
    );
    await scalar(
      fixtureSessionId,
      `CREATE MATERIALIZED VIEW ${identifier(TARGET_SCHEMA)}.${identifier(SUCCESS_MATERIALIZED_VIEW)} AS SELECT 3 AS id`,
      TARGET_DATABASE,
    );
    await scalar(
      fixtureSessionId,
      `GRANT USAGE ON SCHEMA ${identifier(TARGET_SCHEMA)} TO ${identifier(DENIED_ROLE)}`,
      TARGET_DATABASE,
    );
    await scalar(
      fixtureSessionId,
      `GRANT SELECT ON ${identifier(TARGET_SCHEMA)}.${identifier(DENIED_TABLE)} TO ${identifier(DENIED_ROLE)}`,
      TARGET_DATABASE,
    );

    const shared = {
      databaseType: 'postgresql',
      host,
      port,
      database: TARGET_DATABASE,
      sslMode: 'disable',
      connectionTimeout: 8,
      maxPoolSize: 4,
    };
    for (const profile of [
      { ...shared, id: ADMIN_ID, name: ADMIN_NAME, username, password, readOnly: false },
      { ...shared, id: READ_ONLY_ID, name: READ_ONLY_NAME, username, password, readOnly: true },
      {
        ...shared,
        id: DENIED_ID,
        name: DENIED_NAME,
        username: DENIED_ROLE,
        password: `r22_${PREFIX}_secret`,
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
      () => browser.execute(() => innerWidth === 700 && innerHeight === 560),
      { timeout: 5000, timeoutMsg: 'React/Tauri did not reach the 700x560 viewport' },
    );
  });

  after(async () => {
    await closeExtraWindows(mainWindow).catch(() => {});
    await browser.setWindowSize(originalSize.width, originalSize.height).catch(() => {});
    for (const id of savedProfileIds) {
      await invokeBackend('delete_connection', { id }).catch(() => {});
    }
    if (fixtureSessionId) {
      await invokeBackend('disconnect', { dbSessionId: fixtureSessionId }).catch(() => {});
    }
    const cleanup = cleanIsolatedPostgresObjects();
    const artifactDir = process.env.DATAZEN_R22_DROP_RELATION_ARTIFACT_DIR;
    if (artifactDir) {
      fs.mkdirSync(artifactDir, { recursive: true });
      fs.writeFileSync(
        path.join(artifactDir, 'cleanup.json'),
        `${JSON.stringify({ ...cleanup, markerPreserved: true }, null, 2)}\n`,
      );
    }
  });

  it('checks read-only gating, cancellation, ownership denial and table/view deletion', async () => {
    expect(await relationCount(fixtureSessionId, CANCEL_TABLE)).toBe(1);
    expect(await tableRowCount(fixtureSessionId, CANCEL_TABLE)).toBe(CANCEL_ROW_COUNT);
    expect(await relationCount(fixtureSessionId, DENIED_TABLE)).toBe(1);
    expect(await tableRowCount(fixtureSessionId, DENIED_TABLE)).toBe(CANCEL_ROW_COUNT);
    expect(await relationCount(fixtureSessionId, SUCCESS_TABLE)).toBe(1);
    expect(await relationCount(fixtureSessionId, CANCEL_VIEW)).toBe(1);

    await openProfile(READ_ONLY_NAME, CANCEL_TABLE, 'table');
    await openRelationMenu(CANCEL_TABLE, 'table', 'drop', false);
    expect(await $('[data-testid="web-context-item-drop"]').isExisting()).toBe(false);
    await browser.keys('Escape');
    await browser.waitUntil(
      async () => !(await $('[data-testid="web-context-menu"]').isExisting()),
      { timeout: 5000, timeoutMsg: 'Read-only relation context menu did not close' },
    );

    await openProfile(ADMIN_NAME, CANCEL_TABLE, 'table');
    const cancel = await openDropDialog(CANCEL_TABLE, 'table', 'drop', true);
    expect(cancel.menu.entries).toEqual(REACT_TABLE_MENU);
    expect(cancel.dialog.buttons.map((button) => button.label)).toEqual(['Cancel', 'Drop']);
    await browser.keys('Escape');
    await browser.waitUntil(
      async () => !(await $('[data-testid="confirm-dialog-ok"]').isExisting()),
      { timeout: 5000, timeoutMsg: 'Escape did not cancel Drop Table' },
    );
    const focusAfterCancel = await browser.execute(() => {
      const active = document.activeElement instanceof HTMLElement ? document.activeElement : null;
      return (
        active?.dataset.itemName ??
        active?.closest<HTMLElement>('[data-item-name]')?.dataset.itemName ??
        null
      );
    });
    expect(focusAfterCancel).toBe(CANCEL_TABLE);
    expect(await relationCount(fixtureSessionId, CANCEL_TABLE)).toBe(1);
    expect(await tableRowCount(fixtureSessionId, CANCEL_TABLE)).toBe(CANCEL_ROW_COUNT);
    expect(await relationCount(fixtureSessionId, CANCEL_VIEW)).toBe(1);

    await openProfile(DENIED_NAME, DENIED_TABLE, 'table');
    await openDropDialog(DENIED_TABLE, 'table', 'drop', false);
    await $('[data-testid="confirm-dialog-ok"]').click();
    await browser.waitUntil(
      () =>
        browser.execute(() => {
          const text = document.body.innerText.toLowerCase();
          return text.includes('owner') || text.includes('permission');
        }),
      { timeout: 10000, timeoutMsg: 'PostgreSQL ownership failure was not shown' },
    );
    expect(await relationCount(fixtureSessionId, DENIED_TABLE)).toBe(1);
    expect(await tableRowCount(fixtureSessionId, DENIED_TABLE)).toBe(CANCEL_ROW_COUNT);

    for (const [relation, kind, itemId] of [
      [SUCCESS_TABLE, 'table', 'drop'],
      [SUCCESS_VIEW, 'view', 'drop-view'],
      [SUCCESS_MATERIALIZED_VIEW, 'view', 'drop-view'],
    ] as const) {
      await openProfile(ADMIN_NAME, relation, kind);
      await openDropDialog(relation, kind, itemId, false);
      await $('[data-testid="confirm-dialog-ok"]').click();
      await browser.waitUntil(
        () => relationCount(fixtureSessionId, relation).then((count) => count === 0),
        { timeout: 12000, timeoutMsg: `Confirmed drop did not remove ${relation}` },
      );
      const node = kind === 'table' ? 'table' : 'view';
      await browser.waitUntil(
        () =>
          browser.execute(
            (args: { node: string; relation: string; schema: string }) =>
              !Array.from(
                document.querySelectorAll<HTMLElement>('[data-testid="schema-tree-node"]'),
              ).some(
                (row) =>
                  row.dataset.treeNode === args.node &&
                  row.dataset.itemName === args.relation &&
                  row.dataset.objectSchema === args.schema,
              ),
            { node, relation, schema: TARGET_SCHEMA },
          ),
        { timeout: 10000, timeoutMsg: `Dropped relation ${relation} remained in the navigator` },
      );
    }
    expect(await scalar(fixtureSessionId, 'SELECT marker FROM rune_e2e_fixture LIMIT 1')).toBe(
      'datazen-rune-disposable',
    );
  });
});
