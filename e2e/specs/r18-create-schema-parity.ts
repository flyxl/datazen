import { execFileSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { expect, browser, $ } from '@wdio/globals';
import { clickCardConnectButton, openConnectionsWorkspace } from '../helpers.js';

interface SavedConnection {
  id: string;
  name: string;
  databaseType: string;
  host: string;
  port: number;
  database: string;
  group: string;
  username: string;
  password: string;
  readOnly: boolean;
  sslMode: string;
  options: Record<string, unknown>;
}

interface HostSettings extends Record<string, unknown> {
  language?: string;
  theme?: Record<string, unknown>;
}

async function invokeBackend<T>(command: string, args: Record<string, unknown> = {}): Promise<T> {
  const result = await browser.executeAsync(
    (name: string, payload: string, done: (value: unknown) => void) => {
      const internals = (
        window as unknown as {
          __TAURI_INTERNALS__: {
            invoke: (commandName: string, commandArgs: Record<string, unknown>) => Promise<unknown>;
          };
        }
      ).__TAURI_INTERNALS__;
      void internals
        .invoke(name, JSON.parse(payload) as Record<string, unknown>)
        .then((value) => done(value))
        .catch((error: unknown) => done({ __error: String(error) }));
    },
    command,
    JSON.stringify(args),
  );
  if (result && typeof result === 'object' && '__error' in result) {
    throw new Error(String((result as { __error: unknown }).__error));
  }
  return result as T;
}

function postgres(sql: string): string {
  const host = process.env.E2E_PG_HOST ?? '127.0.0.1';
  if (host !== '127.0.0.1')
    throw new Error('R18 requires the isolated loopback PostgreSQL fixture');
  const output = execFileSync(
    process.env.PSQL_PATH ?? '/opt/homebrew/bin/psql',
    [
      '--no-psqlrc',
      '-X',
      '-qAt',
      '-h',
      host,
      '-p',
      process.env.E2E_PG_PORT ?? '5432',
      '-U',
      process.env.E2E_PG_USER ?? 'postgres',
      '-d',
      process.env.E2E_PG_DB ?? 'datazen_e2e',
      '-v',
      'ON_ERROR_STOP=1',
      '-c',
      sql,
    ],
    {
      encoding: 'utf8',
      timeout: 15000,
      env: { ...process.env, PGPASSWORD: process.env.E2E_PG_PASSWORD ?? '' },
    },
  );
  return output.trim();
}

async function getConnections(): Promise<SavedConnection[]> {
  return invokeBackend<SavedConnection[]>('get_connections');
}

const themeMode = process.env.DATAZEN_R18_THEME === 'light' ? 'light' : 'dark';

describe(`R18 ${themeMode} Create Schema`, () => {
  const suffix = randomUUID().replaceAll('-', '').slice(0, 12);
  const connectionId = `r18-${themeMode}-postgres-${suffix}`;
  const connectionName = `R18 ${themeMode} PostgreSQL ${suffix}`;
  const createdSchema = `r18_${themeMode}_created_${suffix}`;
  const cancelledSchema = `r18_${themeMode}_cancelled_${suffix}`;
  const database = process.env.E2E_PG_DB ?? 'datazen_e2e';
  const config: SavedConnection = {
    id: connectionId,
    name: connectionName,
    databaseType: 'postgresql',
    host: process.env.E2E_PG_HOST ?? '127.0.0.1',
    port: Number(process.env.E2E_PG_PORT) || 5432,
    database,
    group: 'E2E 测试',
    username: process.env.E2E_PG_USER ?? 'postgres',
    password: process.env.E2E_PG_PASSWORD ?? '',
    readOnly: false,
    sslMode: 'disable',
    options: {},
  };
  let originalSettings: HostSettings | undefined;
  let originalWindow: { width: number; height: number } | undefined;
  let baselineIds: string[] = [];

  async function openCreateSchemaDialog() {
    const databaseRow = await $(
      `button[data-tree-node="db"][data-conn-id="${connectionId}"][data-db-name="${database}"]`,
    );
    await databaseRow.waitForDisplayed({ timeout: 10000 });
    await browser.execute(
      (id: string, name: string) => {
        const target = document.querySelector<HTMLElement>(
          `button[data-tree-node="db"][data-conn-id="${id}"][data-db-name="${name}"]`,
        );
        if (!target) throw new Error('PostgreSQL database row is not rendered');
        const rect = target.getBoundingClientRect();
        target.dispatchEvent(
          new MouseEvent('contextmenu', {
            bubbles: true,
            cancelable: true,
            clientX: rect.left + rect.width / 2,
            clientY: rect.top + rect.height / 2,
          }),
        );
      },
      connectionId,
      database,
    );
    const menu = await $('[data-testid="web-context-menu"]');
    await menu.waitForDisplayed({ timeout: 8000 });
    const createSchema = await $('[data-testid="web-context-item-create-schema"]');
    await createSchema.waitForDisplayed({ timeout: 5000 });
    const menuLayout = await browser.execute(() => {
      const root = document.querySelector<HTMLElement>('[data-testid="web-context-menu"]');
      const ids = ['batch-export', 'new-table', 'create-schema'];
      const items = ids.flatMap((id) => {
        const item = document.querySelector<HTMLElement>(`[data-testid="web-context-item-${id}"]`);
        if (!item) return [];
        const rect = item.getBoundingClientRect();
        return [{ id, x: rect.x, y: rect.y, width: rect.width, height: rect.height }];
      });
      const rect = root?.getBoundingClientRect();
      return {
        viewport: { width: window.innerWidth, height: window.innerHeight },
        menu: rect ? { x: rect.x, y: rect.y, width: rect.width, height: rect.height } : null,
        items,
      };
    });
    if (!menuLayout.menu) throw new Error('Database context menu geometry is missing');
    expect(menuLayout.menu.x).toBeGreaterThanOrEqual(0);
    expect(menuLayout.menu.y).toBeGreaterThanOrEqual(0);
    expect(menuLayout.menu.x + menuLayout.menu.width).toBeLessThanOrEqual(
      menuLayout.viewport.width,
    );
    expect(menuLayout.menu.y + menuLayout.menu.height).toBeLessThanOrEqual(
      menuLayout.viewport.height,
    );
    const byId = new Map(menuLayout.items.map((item) => [item.id, item]));
    const create = byId.get('create-schema');
    expect(create).toBeDefined();
    expect(create!.x + create!.width).toBeLessThanOrEqual(menuLayout.viewport.width);
    expect(create!.y + create!.height).toBeLessThanOrEqual(menuLayout.viewport.height);
    const newTable = byId.get('new-table');
    if (newTable) expect(newTable.y).toBeLessThan(create!.y);
    const batchExport = byId.get('batch-export');
    if (batchExport && newTable) expect(batchExport.y).toBeLessThan(newTable.y);
    await createSchema.click();
    const dialog = await $('div[role="dialog"][aria-modal="true"]');
    await dialog.waitForDisplayed({ timeout: 5000 });
    const nameInput = await dialog.$('input[placeholder="my_schema"]');
    await nameInput.waitForDisplayed({ timeout: 3000 });
    return { dialog, nameInput };
  }

  async function expectDatabaseFocus(): Promise<void> {
    await browser.waitUntil(
      async () =>
        browser.execute(
          (id: string, name: string) => {
            const active = document.activeElement;
            const row = document.querySelector<HTMLElement>(
              `button[data-tree-node="db"][data-conn-id="${id}"][data-db-name="${name}"]`,
            );
            return active === row;
          },
          connectionId,
          database,
        ),
      {
        timeout: 3000,
        timeoutMsg: 'Create Schema did not restore focus to the originating database row',
      },
    );
  }

  before(async () => {
    await browser.setTimeout({ script: 60000 });
    originalWindow = await browser.getWindowSize();
    originalSettings = await invokeBackend<HostSettings>('get_host_settings');
    await invokeBackend('save_host_settings', {
      settings: {
        ...originalSettings,
        language: 'en',
        theme: { ...(originalSettings.theme ?? {}), mode: themeMode },
      },
    });
    const existing = await getConnections();
    if (existing.some((connection) => connection.id === connectionId)) {
      await invokeBackend('delete_connection', { id: connectionId });
    }
    await invokeBackend('save_connection', { config });
    baselineIds = (await getConnections()).map((connection) => connection.id).sort();
    await browser.execute(() => location.reload());
    await browser.pause(1000);
    await openConnectionsWorkspace();
    expect(await browser.execute(() => document.documentElement.classList.contains('dark'))).toBe(
      themeMode === 'dark',
    );
    await browser.setWindowSize(700, 560);
    expect(await clickCardConnectButton(connectionName)).toBe(true);
    await browser.waitUntil(
      async () =>
        browser.execute(
          (id: string, name: string) =>
            document.querySelector(
              `button[data-tree-node="db"][data-conn-id="${id}"][data-db-name="${name}"]`,
            ) !== null,
          connectionId,
          database,
        ),
      {
        timeout: 15000,
        timeoutMsg: 'The connected PostgreSQL database did not load in Navigator',
      },
    );
  });

  after(async () => {
    try {
      try {
        postgres(`DROP SCHEMA IF EXISTS "${createdSchema}" CASCADE;`);
        postgres(`DROP SCHEMA IF EXISTS "${cancelledSchema}" CASCADE;`);
      } catch {
        // Cleanup is best-effort if the disposable database stopped after a failed run.
      }
      const connections = await getConnections();
      if (connections.some((connection) => connection.id === connectionId)) {
        await invokeBackend('delete_connection', { id: connectionId });
      }
      if (originalSettings) {
        await invokeBackend('save_host_settings', { settings: originalSettings });
      }
      await browser.execute(() => location.reload());
    } finally {
      if (originalWindow) {
        await browser
          .setWindowSize(originalWindow.width, originalWindow.height)
          .catch(() => undefined);
      }
    }
  });

  it('cancels, creates, and rejects a duplicate schema from the database context menu', async () => {
    const cancelled = await openCreateSchemaDialog();
    await browser.setWindowSize(700, 560);
    const layout = await browser.execute(() => {
      const dialog = document.querySelector<HTMLElement>('div[role="dialog"][aria-modal="true"]');
      if (!dialog) return null;
      const rect = dialog.getBoundingClientRect();
      const input = dialog.querySelector<HTMLInputElement>('input[placeholder="my_schema"]');
      const fields = Array.from(dialog.querySelectorAll<HTMLLabelElement>('label')).map(
        (label) => ({
          text: label.textContent?.trim() ?? '',
          rect: label.getBoundingClientRect().toJSON(),
        }),
      );
      const buttons = Array.from(dialog.querySelectorAll<HTMLButtonElement>('button')).map(
        (button) => ({
          text: button.textContent?.trim() ?? '',
          rect: button.getBoundingClientRect().toJSON(),
        }),
      );
      return {
        viewport: { width: window.innerWidth, height: window.innerHeight },
        rect: { x: rect.x, y: rect.y, width: rect.width, height: rect.height },
        title: dialog.getAttribute('aria-label'),
        text: dialog.textContent ?? '',
        inputFocused: document.activeElement === input,
        fields,
        buttons,
      };
    });
    if (!layout) throw new Error('Create Schema dialog geometry is missing');
    expect(layout.rect.x).toBeGreaterThanOrEqual(0);
    expect(layout.rect.y).toBeGreaterThanOrEqual(0);
    expect(layout.rect.x + layout.rect.width).toBeLessThanOrEqual(layout.viewport.width);
    expect(layout.rect.y + layout.rect.height).toBeLessThanOrEqual(layout.viewport.height);
    expect(layout.title).toBe('Create Schema');
    expect(layout.text).toContain('Owner');
    expect(layout.inputFocused).toBe(true);
    expect(
      layout.buttons
        .map((button) => button.text)
        .filter(Boolean)
        .slice(-2),
    ).toEqual(['Cancel', 'Create Schema']);
    const screenshotDir =
      process.env.DATAZEN_R18_DIR ?? path.join(process.env.TMPDIR ?? '/tmp', `r18-${themeMode}`);
    fs.mkdirSync(screenshotDir, { recursive: true });
    await browser.saveScreenshot(
      path.join(screenshotDir, `create-schema-${themeMode}-700x560.png`),
    );
    fs.writeFileSync(
      path.join(screenshotDir, 'layout.json'),
      `${JSON.stringify(layout, null, 2)}\n`,
    );

    await cancelled.nameInput.setValue(cancelledSchema);
    await browser.keys('Escape');
    await browser.waitUntil(async () => !(await cancelled.dialog.isExisting()), {
      timeout: 3000,
      timeoutMsg: 'Escape did not close the Create Schema dialog',
    });
    expect(
      postgres(
        `SELECT count(*) FROM information_schema.schemata WHERE schema_name='${cancelledSchema}';`,
      ),
    ).toBe('0');
    await expectDatabaseFocus();

    const created = await openCreateSchemaDialog();
    await created.nameInput.setValue(createdSchema);
    await browser.keys('Enter');
    await browser.waitUntil(
      async () =>
        postgres(
          `SELECT count(*) FROM information_schema.schemata WHERE schema_name='${createdSchema}';`,
        ) === '1',
      {
        timeout: 15000,
        timeoutMsg: 'Create Schema did not create the isolated PostgreSQL schema',
      },
    );
    await browser.waitUntil(async () => !(await created.dialog.isExisting()), {
      timeout: 5000,
      timeoutMsg: 'Successful schema creation did not close the dialog',
    });
    await browser.waitUntil(
      async () =>
        browser.execute(
          (name: string) =>
            Array.from(document.querySelectorAll<HTMLElement>('[data-tree-node="schema"]')).some(
              (row) => row.dataset.schemaName === name,
            ),
          createdSchema,
        ),
      {
        timeout: 10000,
        timeoutMsg: 'Created schema did not appear in the Navigator catalog',
      },
    );
    await expectDatabaseFocus();

    const duplicate = await openCreateSchemaDialog();
    await duplicate.nameInput.setValue('public');
    await browser.keys('Enter');
    const error = await duplicate.dialog.$('[role="alert"]');
    await error.waitForDisplayed({ timeout: 10000 });
    expect(await error.getText()).not.toBe('');
    expect(
      postgres("SELECT count(*) FROM information_schema.schemata WHERE schema_name='public';"),
    ).toBe('1');
    const buttons = await duplicate.dialog.$$('button');
    let cancelButton: (typeof buttons)[number] | undefined;
    for (const button of buttons) {
      if ((await button.getText()).trim() === 'Cancel') {
        cancelButton = button;
        break;
      }
    }
    if (!cancelButton)
      throw new Error('Create Schema cancel button disappeared after the duplicate error');
    await cancelButton.click();
    await browser.waitUntil(async () => !(await duplicate.dialog.isExisting()), {
      timeout: 3000,
      timeoutMsg: 'Cancel after duplicate error did not close the Create Schema dialog',
    });
    await expectDatabaseFocus();
    expect(
      postgres(
        `SELECT count(*) FROM information_schema.schemata WHERE schema_name='${createdSchema}';`,
      ),
    ).toBe('1');
    expect((await getConnections()).map((connection) => connection.id).sort()).toEqual(baselineIds);
  });
});
