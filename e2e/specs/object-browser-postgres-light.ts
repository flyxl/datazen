import fs from 'node:fs';
import path from 'node:path';
import { expect, browser, $ } from '@wdio/globals';
import {
  clickTableInSidebar,
  closeExtraWindows,
  connectConfig,
  dblclickConnByExactName,
  executeQuery,
  expandConnectedConnectionInNavigator,
  expandSchemaTableCategory,
  findCardByName,
  invokeBackend,
  openConnectionsWorkspace,
} from '../helpers.js';

const READ_ONLY_ID = 'e2e_db_objects_readonly';
const READ_WRITE_ID = 'e2e_db_objects_writable';
const READ_ONLY_NAME = 'E2E PostgreSQL Objects Read Only';
const READ_WRITE_NAME = 'E2E PostgreSQL Objects Writable';
const THEME_MODE = process.env.DATAZEN_E2E_THEME_MODE === 'dark' ? 'dark' : 'light';

type SavedConnection = Record<string, unknown> & { id?: string; database?: string };

function identifier(value: string): string {
  return `"${value.replaceAll('"', '""')}"`;
}

async function clickObjectItem(name: string, schema: string, signature?: string): Promise<void> {
  const clicked = await browser.execute(
    (wantedName: string, wantedSchema: string, wantedSignature: string) => {
      const item = Array.from(
        document.querySelectorAll<HTMLButtonElement>('[data-testid="object-browser-item"]'),
      ).find((candidate) => {
        const text = (candidate.textContent ?? '').replace(/\s+/g, ' ').trim();
        return (
          text.includes(wantedName) &&
          text.includes(wantedSchema) &&
          (wantedSignature.length === 0 || text.includes(`(${wantedSignature})`))
        );
      });
      if (!item) return false;
      item.click();
      return true;
    },
    name,
    schema,
    signature ?? '',
  );
  if (!clicked) {
    const rows = await browser.execute(() =>
      Array.from(document.querySelectorAll('[data-testid="object-browser-item"]')).map((item) =>
        (item.textContent ?? '').replace(/\s+/g, ' ').trim(),
      ),
    );
    throw new Error(
      `Object row not found for ${name} in ${schema}${signature ? ` (${signature})` : ''}: ${JSON.stringify(rows)}`,
    );
  }
  expect(clicked).toBe(true);
}

async function waitForObjectDdl(marker: string): Promise<void> {
  await browser.waitUntil(
    async () =>
      browser
        .execute(() => {
          const root = document.querySelector('[data-testid="object-browser"]');
          const editor = root?.querySelector<HTMLElement>('[data-testid="sql-editor-content"]');
          const host = editor?.closest('.cm-editor') as
            | (HTMLElement & {
                cmView?: { view?: { state?: { doc?: { toString(): string } } } };
              })
            | null
            | undefined;
          return (
            root?.querySelector('pre')?.textContent ??
            host?.cmView?.view?.state?.doc?.toString() ??
            ''
          );
        })
        .then((text) => text.includes(marker)),
    { timeout: 10000, timeoutMsg: `Object definition did not contain ${marker}` },
  );
}

async function selectTableAndOpenObjects(database: string, schema: string, table: string) {
  await expandConnectedConnectionInNavigator();
  await expandSchemaTableCategory(schema, database);
  await clickTableInSidebar(table);
  const objects = await $('[data-testid="content-toolbar-objects"]');
  await objects.waitForDisplayed({ timeout: 10000 });
  await objects.click();
  await $('[data-testid="object-browser"]').waitForDisplayed({ timeout: 10000 });
}

async function openSavedConnection(name: string): Promise<void> {
  expect(await findCardByName(name)).not.toBeNull();
  expect(await dblclickConnByExactName(name)).toBe(true);
  await expandConnectedConnectionInNavigator(name);
}

async function captureLayout(label: string, width: number, height: number): Promise<void> {
  const artifactDir = process.env.DATAZEN_E2E_OBJECTS_ARTIFACT_DIR;
  const geometry = await browser.execute(() => {
    const rect = (element: Element | null) => {
      if (!element) return null;
      const bounds = element.getBoundingClientRect();
      return [bounds.x, bounds.y, bounds.width, bounds.height].map(
        (value) => Math.round(value * 10) / 10,
      );
    };
    const root = document.querySelector('[data-testid="object-browser"]');
    return {
      viewport: { width: window.innerWidth, height: window.innerHeight },
      browser: rect(root),
      list: rect(root?.querySelector('aside') ?? null),
      detail: rect(root?.children.item(1) ?? null),
    };
  });
  expect(geometry.viewport).toEqual({ width, height });
  expect(geometry.browser).not.toBeNull();
  expect(geometry.list).not.toBeNull();
  expect(geometry.detail).not.toBeNull();
  const list = geometry.list as number[];
  const detail = geometry.detail as number[];
  expect(Math.abs(detail[0] - (list[0] + list[2]))).toBeLessThanOrEqual(1);
  if (artifactDir) {
    fs.mkdirSync(artifactDir, { recursive: true });
    await browser.saveScreenshot(path.join(artifactDir, `react-postgres-objects-${label}.png`));
    fs.writeFileSync(
      path.join(artifactDir, `react-postgres-objects-${label}.json`),
      `${JSON.stringify(geometry, null, 2)}\n`,
    );
  }
}

describe(`PostgreSQL object browser ${THEME_MODE} parity`, () => {
  let mainWindow: string;
  let database: string;
  let schema: string;
  let otherSchema: string;
  let fixtureSessionId: string | undefined;

  before(async () => {
    mainWindow = await browser.getWindowHandle();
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
    if (!base?.database || typeof base.host !== 'string') {
      throw new Error('The disposable PostgreSQL worker connection is not available');
    }
    database = base.database;
    const profile = {
      databaseType: 'postgresql',
      host: process.env.E2E_PG_HOST || process.env.PG_HOST || '127.0.0.1',
      port: Number(process.env.E2E_PG_PORT || process.env.PG_PORT) || 5432,
      username: process.env.E2E_PG_USER || process.env.PG_USER || 'wuxiaolong',
      password: process.env.E2E_PG_PASSWORD || process.env.PG_PASSWORD || '',
      database,
      sslMode: 'disable',
      connectionTimeout: 8,
      maxPoolSize: 4,
    };
    await invokeBackend('save_connection', {
      config: { ...profile, id: READ_ONLY_ID, name: READ_ONLY_NAME, readOnly: true },
    });
    await invokeBackend('save_connection', {
      config: { ...profile, id: READ_WRITE_ID, name: READ_WRITE_NAME, readOnly: false },
    });

    schema = `rune_objects_${Math.random().toString(36).slice(2, 10)}`;
    otherSchema = `${schema}_other`;
    fixtureSessionId = await connectConfig(READ_WRITE_ID);
    const first = identifier(schema);
    const second = identifier(otherSchema);
    const statements = [
      `CREATE SCHEMA ${first}`,
      `CREATE SCHEMA ${second}`,
      `CREATE TABLE ${first}.entries(id integer)`,
      `CREATE FUNCTION ${first}.a_lookup(integer) RETURNS integer LANGUAGE sql AS $$ SELECT 34111 $$`,
      `CREATE FUNCTION ${first}.a_lookup(text) RETURNS integer LANGUAGE sql AS $$ SELECT 34222 $$`,
      `CREATE FUNCTION ${second}.a_lookup(integer) RETURNS integer LANGUAGE sql AS $$ SELECT 44111 $$`,
      `CREATE FUNCTION ${first}.z_trigger_fn() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RETURN NEW; END $$`,
      `CREATE TRIGGER fixture_trigger BEFORE INSERT ON ${first}.entries FOR EACH ROW EXECUTE FUNCTION ${first}.z_trigger_fn()`,
      `CREATE PROCEDURE ${first}.fixture_procedure() LANGUAGE sql AS $$ SELECT 34333 $$`,
      `CREATE SEQUENCE ${first}.fixture_sequence START 34444`,
      `CREATE TYPE ${first}.fixture_enum AS ENUM ('fixture_enum_label')`,
    ];
    for (const sql of statements) await executeQuery(fixtureSessionId, sql, database);
    await browser.execute(() => location.reload());
    await $('[data-testid="workspace-nav-databases"]').waitForDisplayed({ timeout: 15000 });
    await openConnectionsWorkspace(mainWindow);
  });

  after(async () => {
    if (fixtureSessionId) {
      try {
        await executeQuery(
          fixtureSessionId,
          `DROP SCHEMA IF EXISTS ${identifier(schema)} CASCADE`,
          database,
        );
        await executeQuery(
          fixtureSessionId,
          `DROP SCHEMA IF EXISTS ${identifier(otherSchema)} CASCADE`,
          database,
        );
      } finally {
        await invokeBackend('disconnect', { dbSessionId: fixtureSessionId }).catch(() => {});
        fixtureSessionId = undefined;
      }
    }
    await closeExtraWindows(mainWindow).catch(() => {});
  });

  it('lists scoped PostgreSQL objects, opens every definition, and gates edits by access mode', async () => {
    await openSavedConnection(READ_ONLY_NAME);
    await selectTableAndOpenObjects(database, schema, 'entries');

    const functionTab = await $('[data-testid="object-browser-function"]');
    await functionTab.waitForDisplayed({ timeout: 8000 });
    await browser.waitUntil(
      async () =>
        browser
          .execute(() => document.querySelectorAll('[data-testid="object-browser-item"]').length)
          .then((count) => count >= 3),
      { timeout: 10000, timeoutMsg: 'PostgreSQL function catalog did not load' },
    );
    const functionItems = await browser.execute(() =>
      Array.from(document.querySelectorAll('[data-testid="object-browser-item"]')).map((item) =>
        (item.textContent ?? '').replace(/\s+/g, ' ').trim(),
      ),
    );
    expect(functionItems.filter((text) => text.includes('a_lookup'))).toHaveLength(3);
    await clickObjectItem('a_lookup', otherSchema, 'integer');
    await waitForObjectDdl('44111');
    await clickObjectItem('a_lookup', schema, 'integer');
    await waitForObjectDdl('34111');
    await clickObjectItem('a_lookup', schema, 'text');
    await waitForObjectDdl('34222');
    expect(await $$('[data-testid="object-browser-execute"]')).toHaveLength(0);
    expect(
      await browser.execute(
        () => document.querySelector('[data-testid="object-browser"] pre') !== null,
      ),
    ).toBe(true);
    await browser.setWindowSize(960, 720);
    await browser.pause(250);
    await captureLayout('960x720', 960, 720);
    await browser.setWindowSize(1440, 900);
    await browser.pause(250);
    await captureLayout('1440x900', 1440, 900);

    for (const [kind, objectName, marker] of [
      ['procedure', 'fixture_procedure', '34333'],
      ['trigger', 'fixture_trigger', 'z_trigger_fn'],
      ['sequence', 'fixture_sequence', '34444'],
      ['type', 'fixture_enum', 'fixture_enum_label'],
    ] as const) {
      await $(`[data-testid="object-browser-${kind}"]`).click();
      await browser.waitUntil(
        async () =>
          browser.execute(
            (name: string) =>
              Array.from(document.querySelectorAll('[data-testid="object-browser-item"]')).some(
                (item) => (item.textContent ?? '').includes(name),
              ),
            objectName,
          ),
        { timeout: 10000, timeoutMsg: `${kind} catalog did not contain ${objectName}` },
      );
      await clickObjectItem(objectName, schema);
      await waitForObjectDdl(marker);
    }

    await openConnectionsWorkspace(mainWindow);
    await openSavedConnection(READ_WRITE_NAME);
    await selectTableAndOpenObjects(database, schema, 'entries');
    await $('[data-testid="object-browser-function"]').waitForDisplayed({ timeout: 8000 });
    await browser.waitUntil(
      async () =>
        browser
          .execute(() => document.querySelectorAll('[data-testid="object-browser-item"]').length)
          .then((count) => count >= 3),
      { timeout: 10000, timeoutMsg: 'Writable PostgreSQL function catalog did not load' },
    );
    await clickObjectItem('a_lookup', schema, 'integer');
    await waitForObjectDdl('34111');
    await $('[data-testid="object-browser-execute"]').waitForDisplayed({ timeout: 5000 });
    expect(
      await browser.execute(
        () => document.querySelector('[data-testid="sql-editor-content"]') !== null,
      ),
    ).toBe(true);

    const sessionId = fixtureSessionId;
    if (!sessionId) throw new Error('The disposable PostgreSQL fixture session was not retained');
    const edited = `CREATE OR REPLACE FUNCTION ${identifier(schema)}.a_lookup(integer) RETURNS integer LANGUAGE sql AS $$ SELECT 35333 $$`;
    const editorUpdated = await browser.execute((value: string) => {
      const editor = document.querySelector<HTMLElement>('[data-testid="sql-editor-content"]');
      const host = editor?.closest('.cm-editor') as
        | (HTMLElement & {
            cmView?: {
              view?: {
                state: { doc: { length: number } };
                dispatch: (transaction: unknown) => void;
              };
            };
          })
        | null
        | undefined;
      const view = host?.cmView?.view;
      if (!view) return false;
      view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: value } });
      return true;
    }, edited);
    expect(editorUpdated).toBe(true);
    await $('[data-testid="object-browser-execute"]').click();
    await browser.waitUntil(
      async () =>
        executeQuery(sessionId, `SELECT ${identifier(schema)}.a_lookup(1)`, database).then(
          (result) => JSON.stringify(result).includes('35333'),
        ),
      {
        timeout: 10000,
        interval: 250,
        timeoutMsg: 'Explicit object DDL did not update the isolated fixture',
      },
    );
    const untouched = await executeQuery(
      sessionId,
      `SELECT ${identifier(schema)}.a_lookup('scope'::text), ${identifier(otherSchema)}.a_lookup(1)`,
      database,
    );
    expect(JSON.stringify(untouched)).toContain('34222');
    expect(JSON.stringify(untouched)).toContain('44111');
  });
});
