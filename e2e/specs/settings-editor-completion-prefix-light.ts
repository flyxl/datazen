import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { createRequire } from 'node:module';
import { expect, browser, $ } from '@wdio/globals';
import {
  clickCardConnectButton,
  closeExtraWindows,
  expandConnectedConnectionInNavigator,
  backFromSettingsInMainWindow,
  invokeBackend,
  openConnectionsWorkspace,
  openQueryTab,
  openSettingsInMainWindow,
  setEditorContent,
  typeAtSelections,
  waitForConnectionToolbar,
} from '../helpers.js';
import { t } from '../i18n.js';

type SqliteFile = {
  exec(sql: string): void;
  close(): void;
};

type StoredSettings = Record<string, unknown> & {
  editorCompletionIncludeTablePrefix?: boolean;
  theme?: unknown;
};
const themeMode: 'light' | 'dark' = process.env.E2E_THEME_MODE === 'dark' ? 'dark' : 'light';

const Sqlite = createRequire(import.meta.url)('better-sqlite3') as new (file: string) => SqliteFile;
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'datazen-editor-prefix-light-'));
const dbPath = path.join(root, 'completion.sqlite');
const connectionId = `editor_prefix_${Date.now().toString(36)}`;
const connectionName = `Editor Prefix ${Date.now().toString(36)}`;
const sql = 'SELECT cus FROM customers AS c';
const settingLabel = t('settings.editorCompletionIncludeTablePrefix');

async function completeCustomerColumn(): Promise<string> {
  await setEditorContent(sql);
  const cursor = sql.indexOf('cus') + 'cus'.length;
  await browser.execute((position: number) => {
    const editor = document.querySelector('[data-testid="sql-editor"]') as
      | (HTMLElement & { cmView?: { view?: { dispatch: (spec: unknown) => void } } })
      | null;
    editor?.cmView?.view?.dispatch({ selection: { anchor: position } });
  }, cursor);
  await typeAtSelections('t');
  await browser.waitUntil(
    async () =>
      browser.execute(() => {
        const popup = document.querySelector('.cm-tooltip-autocomplete');
        return popup?.textContent?.includes('customer_name') ?? false;
      }),
    { timeout: 5000, timeoutMsg: 'customer_name completion did not appear' },
  );
  await browser.keys('Enter');
  return browser.execute(() => {
    const editor = document.querySelector('[data-testid="sql-editor"]') as
      | (HTMLElement & {
          cmView?: { view?: { state?: { doc?: { toString(): string } } } };
        })
      | null;
    return editor?.cmView?.view?.state?.doc?.toString() ?? '';
  });
}

describe(`Settings → Editor completion table prefix (${themeMode})`, () => {
  let mainWindow: string;
  let originalSettings: StoredSettings | undefined;

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    originalSettings = await invokeBackend<StoredSettings>('get_host_settings');
    const theme =
      typeof originalSettings.theme === 'object' && originalSettings.theme !== null
        ? (originalSettings.theme as Record<string, unknown>)
        : {};
    await invokeBackend<void>('save_host_settings', {
      settings: {
        ...originalSettings,
        language: 'zh-CN',
        editorCompletionIncludeTablePrefix: true,
        theme: { ...theme, mode: themeMode, packId: null },
      },
    });

    const sqlite = new Sqlite(dbPath);
    try {
      sqlite.exec(
        "CREATE TABLE customers (customer_name TEXT NOT NULL); INSERT INTO customers VALUES ('fixture')",
      );
    } finally {
      sqlite.close();
    }
    await invokeBackend('save_connection', {
      config: {
        id: connectionId,
        name: connectionName,
        databaseType: 'sqlite',
        host: '',
        port: 0,
        username: '',
        password: '',
        database: dbPath,
        group: 'E2E',
        sslMode: 'disable',
        readOnly: true,
      },
    });
    await browser.refresh();
    await browser.pause(600);
    await openConnectionsWorkspace();
    expect(await clickCardConnectButton(connectionName)).toBe(true);
    await waitForConnectionToolbar();
    await expandConnectedConnectionInNavigator(connectionName);
    await openQueryTab();
  });

  after(async () => {
    await closeExtraWindows(mainWindow).catch(() => {});
    await browser.switchToWindow(mainWindow).catch(() => {});
    await invokeBackend('delete_connection', { id: connectionId }).catch(() => undefined);
    if (originalSettings) {
      await invokeBackend('save_host_settings', { settings: originalSettings }).catch(
        () => undefined,
      );
    }
    await browser.execute(() => location.reload()).catch(() => undefined);
    fs.rmSync(root, { recursive: true, force: true });
  });

  it('toggles prefix insertion, persists after reload, and leaves the SQLite fixture untouched', async () => {
    const dbBefore = fs.readFileSync(dbPath);
    expect(await completeCustomerColumn()).toContain('SELECT c.customer_name FROM customers AS c');
    expect(fs.readFileSync(dbPath)).toEqual(dbBefore);

    await openSettingsInMainWindow('editor');
    const editorNav = await $('[data-testid="settings-nav-editor"]');
    await editorNav.waitForDisplayed({ timeout: 10000 });
    await editorNav.click();
    const toggle = await $(`[role="switch"][aria-label="${settingLabel}"]`);
    await toggle.waitForDisplayed({ timeout: 5000 });
    expect(await toggle.getAttribute('aria-checked')).toBe('true');
    await toggle.click();
    await browser.waitUntil(async () => (await toggle.getAttribute('aria-checked')) === 'false', {
      timeout: 5000,
      timeoutMsg: 'completion table-prefix switch did not turn off',
    });
    const committed = await invokeBackend<StoredSettings>('get_host_settings');
    expect(committed.editorCompletionIncludeTablePrefix).toBe(false);

    await browser.refresh();
    await browser.pause(600);
    await openSettingsInMainWindow('editor');
    await (await $('[data-testid="settings-nav-editor"]')).click();
    const restartedToggle = await $(`[role="switch"][aria-label="${settingLabel}"]`);
    await restartedToggle.waitForDisplayed({ timeout: 5000 });
    expect(await restartedToggle.getAttribute('aria-checked')).toBe('false');

    await backFromSettingsInMainWindow();
    await openConnectionsWorkspace();
    expect(await clickCardConnectButton(connectionName)).toBe(true);
    await waitForConnectionToolbar();
    await expandConnectedConnectionInNavigator(connectionName);
    await openQueryTab();
    expect(await completeCustomerColumn()).toContain('SELECT customer_name FROM customers AS c');
    expect(fs.readFileSync(dbPath)).toEqual(dbBefore);
  });
});
