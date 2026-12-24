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
  group?: string;
  username: string;
  password: string;
  readOnly?: boolean;
  sslMode?: string;
  options?: Record<string, unknown>;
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
  const output = execFileSync(
    process.env.PSQL_PATH ?? '/opt/homebrew/bin/psql',
    [
      '--no-psqlrc',
      '-X',
      '-qAt',
      '-h',
      process.env.E2E_PG_HOST ?? '127.0.0.1',
      '-p',
      process.env.E2E_PG_PORT ?? '5432',
      '-U',
      process.env.E2E_PG_USER ?? 'postgres',
      '-d',
      'postgres',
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

async function openCreateDatabaseDialog(connectionId: string, connectionName: string) {
  const row = await $(`[data-conn-id="${connectionId}"]`);
  await row.waitForDisplayed({ timeout: 10000 });
  await browser.execute((name: string) => {
    const target = Array.from(document.querySelectorAll<HTMLElement>('[data-conn-item]')).find(
      (candidate) =>
        (candidate.textContent ?? '').includes(name) && candidate.dataset.connGroup === 'E2E 测试',
    );
    if (!target) throw new Error('PostgreSQL root connection row is not rendered');
    const rect = target.getBoundingClientRect();
    target.dispatchEvent(
      new MouseEvent('contextmenu', {
        bubbles: true,
        cancelable: true,
        clientX: rect.left + rect.width / 2,
        clientY: rect.top + rect.height / 2,
      }),
    );
  }, connectionName);
  await browser.pause(500);
  const rootMenu = await $('[data-testid="web-context-menu"]');
  await rootMenu.waitForDisplayed({ timeout: 8000 });
  const createMenu = await $('[data-testid="web-context-submenu-trigger-create-new-submenu"]');
  await createMenu.waitForDisplayed({ timeout: 8000 });
  await createMenu.moveTo().catch(() => undefined);
  await browser.execute(() => {
    const trigger = document.querySelector<HTMLElement>(
      '[data-testid="web-context-submenu-trigger-create-new-submenu"]',
    );
    if (!trigger) throw new Error('Create New submenu trigger is missing');
    trigger.dispatchEvent(new MouseEvent('mouseover', { bubbles: true, cancelable: true }));
    trigger.focus();
  });
  await browser.waitUntil(async () => await $('[data-testid="web-context-submenu"]').isExisting(), {
    timeout: 8000,
    timeoutMsg: 'Create Database submenu did not open from the PostgreSQL root context menu',
  });
  const createDatabase = await $('[data-testid="web-context-item-create-database"]');
  await createDatabase.waitForDisplayed({ timeout: 5000 });
  await createDatabase.click();
  const dialog = await $('div[role="dialog"][aria-modal="true"]');
  await dialog.waitForDisplayed({ timeout: 5000 });
  const nameInput = await dialog.$('input[placeholder="my_database"]');
  await nameInput.waitForDisplayed({ timeout: 3000 });
  return { row, dialog, nameInput };
}

async function expectRootFocus(connectionId: string): Promise<void> {
  try {
    await browser.waitUntil(
      async () =>
        browser.execute(
          (id: string) => (document.activeElement as HTMLElement | null)?.dataset.connId === id,
          connectionId,
        ),
      {
        timeout: 3000,
        timeoutMsg: 'Create Database did not restore focus to the PostgreSQL root row',
      },
    );
  } catch (error) {
    const focusState = await browser.execute((id: string) => {
      const active = document.activeElement as HTMLElement | null;
      return {
        tag: active?.tagName ?? null,
        id: active?.id ?? null,
        role: active?.getAttribute('role') ?? null,
        testId: active?.dataset.testid ?? null,
        connId: active?.dataset.connId ?? null,
        text: active?.textContent?.trim().slice(0, 100) ?? '',
        matchingRows: Array.from(
          document.querySelectorAll<HTMLElement>(`[data-conn-id="${id}"]`),
        ).map((row) => ({
          group: row.dataset.connGroup ?? '',
          focused: row === active,
          visible: row.getBoundingClientRect().width > 0,
        })),
      };
    }, connectionId);
    throw new Error(`${String(error)}; focus state: ${JSON.stringify(focusState)}`);
  }
}

const themeMode = process.env.DATAZEN_R17_THEME === 'light' ? 'light' : 'dark';

describe(`R17 ${themeMode} Create Database`, () => {
  const suffix = randomUUID().replaceAll('-', '').slice(0, 12);
  const connectionId = `r17-${themeMode}-postgres-${suffix}`;
  const connectionName = `R17 ${themeMode} PostgreSQL ${suffix}`;
  const createdDatabase = `r17_${themeMode}_created_${suffix}`;
  const cancelledDatabase = `r17_${themeMode}_cancelled_${suffix}`;
  const port = Number(process.env.E2E_PG_PORT) || 5432;
  const config: SavedConnection = {
    id: connectionId,
    name: connectionName,
    databaseType: 'postgresql',
    host: process.env.E2E_PG_HOST ?? '127.0.0.1',
    port,
    database: '',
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
    expect(await clickCardConnectButton(connectionName)).toBe(true);
    await browser.waitUntil(
      async () => browser.execute(() => document.querySelector('[data-tree-node="db"]') !== null),
      {
        timeout: 15000,
        timeoutMsg: 'The connected PostgreSQL root did not load its database catalog',
      },
    );
  });

  after(async () => {
    try {
      try {
        if (
          postgres(`SELECT count(*) FROM pg_database WHERE datname='${createdDatabase}';`) === '1'
        ) {
          postgres(`DROP DATABASE ${createdDatabase};`);
        }
      } catch {
        // The disposable cluster may already have stopped after a failed run.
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

  it('cancels, creates, and rejects duplicate databases from the connected PostgreSQL root', async () => {
    const cancelled = await openCreateDatabaseDialog(connectionId, connectionName);
    await browser.setWindowSize(700, 560);
    const layout = await browser.execute(() => {
      const dialog = document.querySelector<HTMLElement>('div[role="dialog"][aria-modal="true"]');
      if (!dialog) return null;
      const { x, y, width, height } = dialog.getBoundingClientRect();
      const title = dialog.getAttribute('aria-label');
      const input = dialog.querySelector<HTMLInputElement>('input[placeholder="my_database"]');
      const fields = Array.from(dialog.querySelectorAll<HTMLLabelElement>('label')).map(
        (label) => ({
          text: label.textContent?.trim() ?? '',
          labelRect: label.getBoundingClientRect().toJSON(),
          controlRect:
            label.parentElement
              ?.querySelector<HTMLInputElement>('input')
              ?.getBoundingClientRect()
              .toJSON() ?? null,
        }),
      );
      const buttons = Array.from(dialog.querySelectorAll<HTMLButtonElement>('button')).map(
        (button) => ({
          text: button.textContent?.trim() ?? '',
          label: button.getAttribute('aria-label'),
          rect: button.getBoundingClientRect().toJSON(),
        }),
      );
      return {
        viewportWidth: window.innerWidth,
        viewportHeight: window.innerHeight,
        rect: { x, y, width, height },
        title,
        inputFocused: document.activeElement === input,
        fields,
        buttons,
      };
    });
    if (!layout) throw new Error('Create Database dialog geometry is missing');
    expect(layout.rect.x).toBeGreaterThanOrEqual(0);
    expect(layout.rect.y).toBeGreaterThanOrEqual(0);
    expect(layout.rect.x + layout.rect.width).toBeLessThanOrEqual(layout.viewportWidth);
    expect(layout.rect.y + layout.rect.height).toBeLessThanOrEqual(layout.viewportHeight);
    expect(layout.title).toBe('Create Database');
    expect(layout.inputFocused).toBe(true);
    const footerLabels = layout.buttons.map((button) => button.text).filter(Boolean);
    expect(footerLabels.slice(-2)).toEqual(['Cancel', 'Create Database']);
    const screenshotDir =
      process.env.DATAZEN_E2E_R17_DIR ??
      path.join(process.env.TMPDIR ?? '/tmp', `r17-${themeMode}`);
    fs.mkdirSync(screenshotDir, { recursive: true });
    await browser.saveScreenshot(
      path.join(screenshotDir, `create-database-${themeMode}-700x560.png`),
    );
    fs.writeFileSync(
      path.join(screenshotDir, 'layout.json'),
      `${JSON.stringify(layout, null, 2)}\n`,
    );

    await cancelled.nameInput.setValue(cancelledDatabase);
    await browser.keys('Escape');
    await browser.waitUntil(async () => !(await cancelled.dialog.isExisting()), {
      timeout: 3000,
      timeoutMsg: 'Escape did not close the Create Database dialog',
    });
    expect(postgres(`SELECT count(*) FROM pg_database WHERE datname='${cancelledDatabase}';`)).toBe(
      '0',
    );
    await expectRootFocus(connectionId);

    const created = await openCreateDatabaseDialog(connectionId, connectionName);
    await created.nameInput.setValue(createdDatabase);
    await browser.keys('Enter');
    await browser.waitUntil(
      async () =>
        postgres(`SELECT count(*) FROM pg_database WHERE datname='${createdDatabase}';`) === '1',
      {
        timeout: 15000,
        timeoutMsg: 'Create Database did not create the isolated PostgreSQL database',
      },
    );
    await browser.waitUntil(async () => !(await created.dialog.isExisting()), {
      timeout: 5000,
      timeoutMsg: 'Successful database creation did not close the dialog',
    });
    await browser.waitUntil(
      async () =>
        browser.execute(
          (name: string) =>
            document.querySelector(`[data-tree-node="db"][data-db-name="${name}"]`) !== null,
          createdDatabase,
        ),
      { timeout: 10000, timeoutMsg: 'Created database did not appear in the Navigator catalog' },
    );

    const duplicate = await openCreateDatabaseDialog(connectionId, connectionName);
    await duplicate.nameInput.setValue('datazen_e2e');
    await browser.keys('Enter');
    const error = await duplicate.dialog.$('[role="alert"]');
    await error.waitForDisplayed({ timeout: 10000 });
    expect(await error.getText()).not.toBe('');
    expect(postgres(`SELECT count(*) FROM pg_database WHERE datname='${createdDatabase}';`)).toBe(
      '1',
    );
    const buttons = await duplicate.dialog.$$('button');
    let cancelButton: (typeof buttons)[number] | undefined;
    for (const button of buttons) {
      if ((await button.getText()).trim() === 'Cancel') {
        cancelButton = button;
        break;
      }
    }
    if (!cancelButton)
      throw new Error('Create Database cancel button disappeared after the duplicate error');
    await cancelButton.click();
    await browser.waitUntil(async () => !(await duplicate.dialog.isExisting()), {
      timeout: 3000,
      timeoutMsg: 'Cancel after duplicate error did not close the Create Database dialog',
    });
    await expectRootFocus(connectionId);
    expect((await getConnections()).map((connection) => connection.id).sort()).toEqual(baselineIds);
  });
});
