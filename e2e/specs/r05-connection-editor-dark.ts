import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { createRequire } from 'node:module';
import { expect, browser, $ } from '@wdio/globals';
import {
  clickNavigatorRefresh,
  closeNewConnectionDialogFromUi,
  expandAllGroups,
  invokeBackend,
  openNewConnectionDialogFromUi,
  selectDzOptionInWrap,
} from '../helpers.js';
import { t } from '../i18n.js';

type ConnectionRecord = {
  id: string;
  name: string;
  databaseType: string;
  host?: string;
  port?: number;
  database?: string;
  username?: string;
  sslMode?: string;
  readOnly?: boolean;
  group?: string;
};

type DialogLayout = {
  viewport: [number, number];
  dialog: [number, number, number, number] | null;
  header: [number, number, number, number] | null;
  sidebar: [number, number, number, number] | null;
  form: [number, number, number, number] | null;
  footer: [number, number, number, number] | null;
  footerOrder: string[];
  footerButtons: { testId: string; rect: [number, number, number, number] }[];
  sectionOrder: string[];
  focused: string | null;
  overflow: string[];
};

type SavedTunnel = { id: string; name: string };
type SqliteFile = { exec(sql: string): void; close(): void };

const Sqlite = createRequire(import.meta.url)('better-sqlite3') as new (file: string) => SqliteFile;

const evidenceDirectory = process.env.DATAZEN_R05_EVIDENCE_DIR;
const temporaryRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'datazen-r05-dark-'));
const sqlitePath = path.join(temporaryRoot, 'r05-dark.sqlite');
const connectionId = `r05-dark-${Date.now().toString(36)}`;
const connectionName = 'R05 dark saved editor fixture';
const groupName = 'R05 Dark Fixture';

describe('R05 Dark connection editor parity', () => {
  let originalSettings: Record<string, unknown> | undefined;

  before(async () => {
    originalSettings = await invokeBackend<Record<string, unknown>>('get_host_settings');
    const currentTheme =
      typeof originalSettings.theme === 'object' && originalSettings.theme !== null
        ? (originalSettings.theme as Record<string, unknown>)
        : {};
    await invokeBackend('save_host_settings', {
      settings: {
        ...originalSettings,
        language: 'zh-CN',
        theme: { ...currentTheme, mode: 'dark', packId: null },
      },
    });
    const fixture = new Sqlite(sqlitePath);
    try {
      fixture.exec(
        "CREATE TABLE customers (id INTEGER PRIMARY KEY, customer_name TEXT NOT NULL); INSERT INTO customers VALUES (1, 'r05-dark-fixture');",
      );
    } finally {
      fixture.close();
    }
    await browser.refresh();
    await $('[data-testid="workspace-nav-databases"]').waitForDisplayed({ timeout: 15000 });
    expect(await isDarkTheme()).toBe(true);
  });

  after(async () => {
    await closeNewConnectionDialogFromUi().catch(() => undefined);
    await invokeBackend('delete_connection', { id: connectionId }).catch(() => undefined);
    const tunnels = await invokeBackend<SavedTunnel[]>('get_tunnels').catch(() => []);
    for (const tunnel of tunnels) {
      if (tunnel.name.startsWith('R05 Dark E2E')) {
        await invokeBackend('delete_tunnel', { id: tunnel.id }).catch(() => undefined);
      }
    }
    if (originalSettings) {
      await invokeBackend('save_host_settings', { settings: originalSettings }).catch(
        () => undefined,
      );
      await browser.refresh().catch(() => undefined);
    }
    fs.rmSync(temporaryRoot, { recursive: true, force: true });
  });

  it('opens the actual New entry, keeps fields in bounds at wide and narrow sizes, and cancels without saving', async () => {
    const before = await invokeBackend<ConnectionRecord[]>('get_connections');

    await browser.setWindowSize(1440, 900);
    await openNewConnectionDialogFromUi();
    expect(await isDarkTheme()).toBe(true);
    expect(await $('[data-testid="new-conn-name"]').isFocused()).toBe(true);
    expect(await $('[data-testid="new-conn-driver-postgresql"]').isDisplayed()).toBe(true);
    let layout = await dialogLayout();
    assertDialogLayout(layout, [1440, 900]);
    await saveSnapshot('new-dialog-dark-1440x900', layout);

    await browser.setWindowSize(640, 480);
    layout = await dialogLayout();
    assertDialogLayout(layout, [640, 480]);
    await saveSnapshot('new-dialog-dark-640x480', layout);

    await $('[data-testid="new-conn-driver-mysql"]').click();
    expect(await hasInputValue('3306')).toBe(true);
    await $('[data-testid="new-conn-driver-sqlite"]').click();
    await expect(await $('input[placeholder="/path/to/db.sqlite"]')).toBeDisplayed();
    await expect(await $('input[placeholder="prod-db.example.com"]')).not.toBeExisting();

    await browser.execute(() => {
      const dialog = document.querySelector<HTMLElement>('[data-testid="new-connection-dialog"]');
      const focusable = dialog?.querySelectorAll<HTMLElement>(
        'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
      );
      focusable?.item(focusable.length - 1)?.focus();
    });
    await browser.keys('Tab');
    const tabWrapped = await browser.execute(() => {
      const dialog = document.querySelector<HTMLElement>('[data-testid="new-connection-dialog"]');
      if (!dialog) return false;
      const focusable = Array.from(
        dialog.querySelectorAll<HTMLElement>(
          'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
        ),
      ).filter((element) => element.getAttribute('aria-hidden') !== 'true');
      return document.activeElement === focusable[0];
    });
    expect(tabWrapped).toBe(true);

    await browser.keys('Escape');
    await $('[data-testid="new-connection-dialog"]').waitForExist({ reverse: true });
    const after = await invokeBackend<ConnectionRecord[]>('get_connections');
    expect(after.map((connection) => connection.id).sort()).toEqual(
      before.map((connection) => connection.id).sort(),
    );
    expect(await isCreateEntryFocused()).toBe(true);
  });

  it('edits a saved profile through its Navigator menu and persists or cancels advanced and driver changes', async () => {
    await browser.setWindowSize(1440, 900);
    const original: ConnectionRecord & {
      colorTag: string;
      options: Record<string, unknown>;
    } = {
      id: connectionId,
      name: connectionName,
      databaseType: 'postgresql',
      host: '127.0.0.1',
      port: 5432,
      database: 'r05_isolated',
      username: 'fixture_user',
      sslMode: 'disable',
      readOnly: false,
      group: groupName,
      colorTag: '#3b82f6',
      options: { retainedFixtureOption: true },
    };
    await invokeBackend('save_connection', { config: original });
    await clickNavigatorRefresh();
    await expandAllGroups();

    const editor = await openSavedEditor(connectionName);
    expect(await editor.getAttribute('aria-label')).toBe(t('common.editConnection'));
    await expect(await editor.$('[data-testid="new-conn-name"]')).toHaveValue(connectionName);
    expect(await isDarkTheme()).toBe(true);
    let layout = await dialogLayout();
    assertDialogLayout(layout, [1440, 900]);
    await saveSnapshot('saved-editor-dark-1440x900', layout);

    const clearLabel = await editor.$(`label*=${t('newConn.clearStoredCredentials')}`);
    await expect(clearLabel).toBeDisplayed();
    const clearCheckbox = await clearLabel.$('input[type="checkbox"]');
    expect(await clearCheckbox.isSelected()).toBe(false);
    await clearCheckbox.click();
    await editor.$('[data-testid="new-conn-cancel"]').click();
    await editor.waitForExist({ reverse: true });
    const unchanged = (await invokeBackend<ConnectionRecord[]>('get_connections')).find(
      (connection) => connection.id === connectionId,
    );
    expect(unchanged).toMatchObject({
      name: connectionName,
      databaseType: 'postgresql',
      port: 5432,
      readOnly: false,
      sslMode: 'disable',
      group: groupName,
    });

    const switched = await openSavedEditor(connectionName);
    await $('[data-testid="new-conn-driver-mysql"]').click();
    expect(await hasInputValue('3306')).toBe(true);
    await switched.$('[data-testid="new-conn-cancel"]').click();
    await switched.waitForExist({ reverse: true });
    expect(await $(`[data-conn-item][data-conn-name="${connectionName}"]`).isFocused()).toBe(true);
    const stillOriginal = (await invokeBackend<ConnectionRecord[]>('get_connections')).find(
      (connection) => connection.id === connectionId,
    );
    expect(stillOriginal).toMatchObject({ databaseType: 'postgresql', port: 5432 });

    const advanced = await openSavedEditor(connectionName);
    await advanced.$('[data-testid="new-conn-name"]').setValue('R05 dark edited profile');
    await $('[data-testid="new-conn-ssl-mode"]').waitForDisplayed({ timeout: 5000 });
    await saveSnapshot('saved-editor-advanced-dark-1440x900', await dialogLayout());
    await selectDzOptionInWrap('new-conn-ssl-mode', t('newConn.sslRequire'));
    const readOnly = await advanced
      .$(`label*=${t('newConn.readOnly')}`)
      .$('input[type="checkbox"]');
    await readOnly.click();
    const host = await advanced.$('input[placeholder="prod-db.example.com"]');
    await host.setValue('');
    await advanced.$('[data-testid="new-conn-save"]').click();
    await expect(await advanced).toHaveText(expect.stringContaining(t('newConn.required')));
    const rejected = (await invokeBackend<ConnectionRecord[]>('get_connections')).find(
      (connection) => connection.id === connectionId,
    );
    expect(rejected).toMatchObject({
      name: connectionName,
      host: '127.0.0.1',
      sslMode: 'disable',
      readOnly: false,
    });
    await host.setValue('127.0.0.1');
    await advanced.$('[data-testid="new-conn-save"]').click();
    await advanced.waitForExist({ reverse: true });

    const committed = (await invokeBackend<ConnectionRecord[]>('get_connections')).find(
      (connection) => connection.id === connectionId,
    );
    expect(committed).toMatchObject({
      name: 'R05 dark edited profile',
      databaseType: 'postgresql',
      sslMode: 'require',
      readOnly: true,
      group: groupName,
    });
    await clickNavigatorRefresh();
  });

  it('switches the real inline tunnel form through SSH, HTTP, and WebSocket and cancels preset creation', async () => {
    const tunnelsBefore = await invokeBackend<SavedTunnel[]>('get_tunnels');
    await browser.setWindowSize(960, 640);
    await openNewConnectionDialogFromUi();
    await $('[data-testid="new-conn-advanced-toggle"]').click();
    const tunnelToggle = await $('[data-testid="new-conn-tunnel-toggle"]');
    if ((await tunnelToggle.getAttribute('aria-expanded')) !== 'true') {
      await tunnelToggle.click();
    }
    await selectDzOptionInWrap('new-conn-tunnel-source', t('newConn.savedTunnelNone'));

    await selectDzOptionInWrap('new-conn-tunnel-kind', t('newConn.tunnelHttpProxy'));
    await expect(await $('[data-testid="new-conn-http-proxy-fields"]')).toBeDisplayed();
    let layout = await dialogLayout();
    assertDialogLayout(layout, [960, 640]);
    await saveSnapshot('http-tunnel-dark-960x640', layout);

    await selectDzOptionInWrap('new-conn-tunnel-kind', t('newConn.tunnelWebSocket'));
    await expect(await $('[data-testid="new-conn-ws-fields"]')).toBeDisplayed();
    await expect(await $('[data-testid="new-conn-http-proxy-fields"]')).not.toBeDisplayed();
    layout = await dialogLayout();
    assertDialogLayout(layout, [960, 640]);
    await saveSnapshot('websocket-tunnel-dark-960x640', layout);

    await selectDzOptionInWrap('new-conn-tunnel-kind', t('newConn.tunnelSsh'));
    await expect(await $('input[placeholder="ssh.example.com"]')).toBeDisplayed();
    await expect(await $('[data-testid="new-conn-ssh-auth-agent"]')).toBeDisplayed();
    layout = await dialogLayout();
    assertDialogLayout(layout, [960, 640]);
    await saveSnapshot('ssh-tunnel-dark-960x640', layout);

    await $('input[placeholder="ssh.example.com"]').setValue('127.0.0.1');
    await $('input[placeholder="root"]').setValue('r05_fixture_user');
    await $('[data-testid="new-conn-ssh-auth-agent"]').click();

    await $('[data-testid="new-conn-tunnel-save-as"]').click();
    const saveDialog = await $('[data-testid="save-tunnel-confirm"]');
    await saveDialog.waitForDisplayed();
    const saveLayout = await browser.execute(() => {
      const input = document.querySelector<HTMLElement>('[data-testid="save-tunnel-name"]');
      const panel = input?.closest('[role="dialog"]');
      const cancel = document.querySelector<HTMLElement>('[data-testid="save-tunnel-cancel"]');
      const confirm = document.querySelector<HTMLElement>('[data-testid="save-tunnel-confirm"]');
      if (!input || !panel || !cancel || !confirm) return null;
      const bounds = panel.getBoundingClientRect();
      const cancelBounds = cancel.getBoundingClientRect();
      const confirmBounds = confirm.getBoundingClientRect();
      return {
        viewport: [innerWidth, innerHeight] as [number, number],
        dialog: [bounds.x, bounds.y, bounds.width, bounds.height] as [
          number,
          number,
          number,
          number,
        ],
        cancel: [cancelBounds.x, cancelBounds.y, cancelBounds.width, cancelBounds.height],
        confirm: [confirmBounds.x, confirmBounds.y, confirmBounds.width, confirmBounds.height],
      };
    });
    expect(saveLayout).not.toBeNull();
    if (!saveLayout) throw new Error('The save-tunnel dialog geometry is missing');
    expect(Math.abs(saveLayout.dialog[0] + saveLayout.dialog[2] / 2 - 480)).toBeLessThanOrEqual(2);
    expect(Math.abs(saveLayout.dialog[1] + saveLayout.dialog[3] / 2 - 320)).toBeLessThanOrEqual(2);
    expect(saveLayout.cancel[0]).toBeLessThan(saveLayout.confirm[0]);
    if (evidenceDirectory) {
      fs.mkdirSync(evidenceDirectory, { recursive: true });
      fs.writeFileSync(
        path.join(evidenceDirectory, 'save-tunnel-dark-960x640.json'),
        `${JSON.stringify(saveLayout, null, 2)}\n`,
      );
      await browser.saveScreenshot(path.join(evidenceDirectory, 'save-tunnel-dark-960x640.png'));
    }
    await $('[data-testid="save-tunnel-name"]').setValue('R05 Dark E2E cancelled preset');
    await $('[data-testid="save-tunnel-cancel"]').click();
    await $('[data-testid="save-tunnel-confirm"]').waitForExist({ reverse: true });
    const tunnelsAfter = await invokeBackend<SavedTunnel[]>('get_tunnels');
    expect(tunnelsAfter.map((tunnel) => tunnel.id).sort()).toEqual(
      tunnelsBefore.map((tunnel) => tunnel.id).sort(),
    );
    await closeNewConnectionDialogFromUi();
  });
});

async function isDarkTheme(): Promise<boolean> {
  return browser.execute(() => document.documentElement.classList.contains('dark'));
}

async function hasInputValue(value: string): Promise<boolean> {
  return browser.execute(
    (expected) =>
      Array.from(document.querySelectorAll<HTMLInputElement>('input')).some(
        (input) => input.value === expected,
      ),
    value,
  );
}

async function isCreateEntryFocused(): Promise<boolean> {
  return browser.execute(() => {
    const active = document.activeElement as HTMLElement | null;
    return (
      active?.dataset.testid === 'new-connection-button' ||
      active?.dataset.testid === 'empty-new-connection-button'
    );
  });
}

async function dialogLayout(): Promise<DialogLayout> {
  return browser.execute(() => {
    const rect = (element: Element | null | undefined) => {
      if (!element) return null;
      const bounds = element.getBoundingClientRect();
      return [bounds.x, bounds.y, bounds.width, bounds.height] as [number, number, number, number];
    };
    const dialog = document.querySelector<HTMLElement>('[data-testid="new-connection-dialog"]');
    const children = dialog ? Array.from(dialog.children) : [];
    const body = children[1] as HTMLElement | undefined;
    const main = body?.children[1] as HTMLElement | undefined;
    const footer = main?.children[1] as HTMLElement | undefined;
    const form = main?.children[0] as HTMLElement | undefined;
    const controls = dialog
      ? Array.from(dialog.querySelectorAll<HTMLElement>('input,button,[role="combobox"]'))
      : [];
    const dialogBounds = dialog?.getBoundingClientRect();
    return {
      viewport: [innerWidth, innerHeight] as [number, number],
      dialog: rect(dialog),
      header: rect(children[0]),
      sidebar: rect(body?.children[0]),
      form: rect(form),
      footer: rect(footer),
      footerOrder: footer
        ? Array.from(footer.querySelectorAll<HTMLButtonElement>('button')).map(
            (button) => button.dataset.testid ?? '',
          )
        : [],
      footerButtons: footer
        ? Array.from(footer.querySelectorAll<HTMLButtonElement>('button')).map((button) => {
            const bounds = button.getBoundingClientRect();
            return {
              testId: button.dataset.testid ?? '',
              rect: [bounds.x, bounds.y, bounds.width, bounds.height] as [
                number,
                number,
                number,
                number,
              ],
            };
          })
        : [],
      sectionOrder: body
        ? Array.from(body.children).map((element) => element.tagName.toLowerCase())
        : [],
      focused: (document.activeElement as HTMLElement | null)?.dataset.testid ?? null,
      overflow:
        dialog && dialogBounds
          ? controls
              .filter((element) => {
                const bounds = element.getBoundingClientRect();
                return (
                  bounds.width > 0 &&
                  (bounds.left < dialogBounds.left - 1 || bounds.right > dialogBounds.right + 1)
                );
              })
              .map((element) => element.dataset.testid ?? element.tagName.toLowerCase())
          : [],
    };
  });
}

function assertDialogLayout(layout: DialogLayout, viewport: [number, number]): void {
  expect(layout.viewport).toEqual(viewport);
  expect(layout.dialog).not.toBeNull();
  expect(layout.header).not.toBeNull();
  expect(layout.sidebar).not.toBeNull();
  expect(layout.form).not.toBeNull();
  expect(layout.footer).not.toBeNull();
  const [x, y, width, height] = layout.dialog!;
  expect(Math.abs(x + width / 2 - viewport[0] / 2)).toBeLessThanOrEqual(2);
  expect(Math.abs(y + height / 2 - viewport[1] / 2)).toBeLessThanOrEqual(2);
  expect(height).toBeCloseTo(Math.min(680, viewport[1] * 0.85), 0);
  expect(layout.sectionOrder).toEqual(['aside', 'main']);
  expect(layout.footerOrder).toEqual([
    'new-conn-test-connection',
    'new-conn-cancel',
    'new-conn-save',
  ]);
  expect(layout.footerButtons.map((button) => button.testId)).toEqual(layout.footerOrder);
  const buttonTop = Math.min(...layout.footerButtons.map((button) => button.rect[1]));
  const buttonBottom = Math.max(
    ...layout.footerButtons.map((button) => button.rect[1] + button.rect[3]),
  );
  expect(buttonBottom - buttonTop).toBeLessThanOrEqual(37);
  expect(layout.overflow).toEqual([]);
}

async function saveSnapshot(name: string, layout: DialogLayout): Promise<void> {
  if (!evidenceDirectory) return;
  fs.mkdirSync(evidenceDirectory, { recursive: true });
  fs.writeFileSync(
    path.join(evidenceDirectory, `${name}.json`),
    `${JSON.stringify(layout, null, 2)}\n`,
  );
  await browser.saveScreenshot(path.join(evidenceDirectory, `${name}.png`));
}

async function openSavedEditor(name: string) {
  const selector = `[data-conn-item][data-conn-name="${name}"]`;
  const row = await $(selector);
  await row.waitForDisplayed({ timeout: 10000 });
  await browser.execute((rowSelector) => {
    const element = document.querySelector<HTMLElement>(rowSelector);
    if (!element) throw new Error('Saved R05 connection row is missing');
    const bounds = element.getBoundingClientRect();
    element.dispatchEvent(
      new MouseEvent('contextmenu', {
        bubbles: true,
        cancelable: true,
        clientX: bounds.left + bounds.width / 2,
        clientY: bounds.top + bounds.height / 2,
      }),
    );
  }, selector);
  await browser.pause(300);
  await browser.execute(() => {
    const trigger = document.querySelector<HTMLElement>(
      '[data-testid="web-context-submenu-trigger-connection-submenu"]',
    );
    if (!trigger) throw new Error('Connection context submenu is missing');
    trigger.dispatchEvent(new MouseEvent('mouseenter', { bubbles: true }));
    trigger.focus();
  });
  await $('[data-testid="web-context-submenu"]').waitForDisplayed({ timeout: 5000 });
  await $('[data-testid="web-context-item-edit-connection"]').click();
  const editor = await $('[data-testid="new-connection-dialog"]');
  await editor.waitForDisplayed({ timeout: 5000 });
  return editor;
}
