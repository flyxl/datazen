/** R06 Dark: connection share dialog, injected file-picker results, and round-trip. */
import { expect, browser, $, $$ } from '@wdio/globals';
import fs from 'node:fs';
import path from 'node:path';
import { openConnectionsWorkspace } from '../helpers.js';

interface SavedConnection {
  id: string;
  name: string;
}

function record(value: unknown): Record<string, unknown> {
  return value !== null && typeof value === 'object' && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {};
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
      const parsed = JSON.parse(payload) as Record<string, unknown>;
      void internals
        .invoke(name, parsed)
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

async function getConnectionIds(): Promise<string[]> {
  const connections = await invokeBackend<SavedConnection[]>('get_connections');
  return connections.map((connection) => connection.id).sort();
}

async function openImportDialog() {
  const emptyEntry = await $('[data-testid="empty-import-connections-button"]');
  const entry = (await emptyEntry.isExisting())
    ? emptyEntry
    : await $('[data-testid="import-connections-button"]');
  await entry.waitForDisplayed({ timeout: 10000 });
  const triggerId = await entry.getAttribute('data-testid');
  if (!triggerId) throw new Error('Connection import entry is missing its test id');
  await entry.click();
  const dialog = await $('div[role="dialog"][aria-modal="true"]');
  await dialog.waitForDisplayed({ timeout: 5000 });
  return { entry, dialog, triggerId };
}

async function clickDialogPrimary(dialog: Awaited<ReturnType<typeof openImportDialog>>['dialog']) {
  const buttons = await dialog.$$('button');
  const primary = buttons[buttons.length - 1];
  if (!primary) throw new Error('Connection import primary action is missing');
  await primary.click();
}

async function expectTriggerFocus(triggerId: string): Promise<void> {
  await browser.waitUntil(
    async () =>
      browser.execute(
        (expectedId: string) =>
          (document.activeElement as HTMLElement | null)?.dataset.testid === expectedId,
        triggerId,
      ),
    {
      timeout: 3000,
      timeoutMsg: 'Connection import dialog did not restore focus to its parent entry',
    },
  );
}

describe('R06 Dark connection import/export', () => {
  const password = 'fixture-only-password';
  const fixtureIds = ['r06-dark-fixture-1', 'r06-dark-fixture-2', 'r06-dark-fixture-3'];
  let archivePath = '';
  let baselineIds: string[] = [];
  let originalSettings: Record<string, unknown> | undefined;
  let originalWindow: { width: number; height: number } | undefined;

  before(async () => {
    await browser.setTimeout({ script: 60000 });
    originalWindow = await browser.getWindowSize();
    archivePath = path.join(
      process.cwd(),
      'e2e',
      'fixtures',
      'r06-dark-connection-share.datazenconnection',
    );
    if (!fs.existsSync(archivePath) || fs.statSync(archivePath).size < 66) {
      throw new Error('The synthetic encrypted R06 fixture is missing or incomplete');
    }

    await invokeBackend('test_reset_dialog_queue');
    const settings = await invokeBackend<Record<string, unknown>>('get_host_settings');
    originalSettings = settings;
    const ui = record(settings.ui);
    await invokeBackend('save_host_settings', {
      settings: {
        ...settings,
        ui: { ...ui, language: 'zh-CN', themeMode: 'dark' },
        onboarding: { completed: true, version: 1 },
      },
    });

    const beforeCleanup = await getConnectionIds();
    for (const id of fixtureIds) {
      if (beforeCleanup.includes(id)) await invokeBackend('delete_connection', { id });
    }
    baselineIds = await getConnectionIds();
    await browser.execute(() => location.reload());
    await browser.pause(1200);
    await openConnectionsWorkspace();
    await browser.waitUntil(
      async () => browser.execute(() => document.documentElement.classList.contains('dark')),
      { timeout: 10000, timeoutMsg: 'Dark appearance was not applied to the connection workspace' },
    );
    expect(await getConnectionIds()).toEqual(baselineIds);
  });

  after(async () => {
    try {
      await invokeBackend('test_reset_dialog_queue');
      const current = await getConnectionIds();
      for (const id of fixtureIds) {
        if (current.includes(id)) await invokeBackend('delete_connection', { id });
      }
      if (originalSettings) {
        await invokeBackend('save_host_settings', { settings: originalSettings });
      }
      await browser.execute(() => location.reload());
      await browser.pause(500);
    } finally {
      if (originalWindow) {
        await browser
          .setWindowSize(originalWindow.width, originalWindow.height)
          .catch(() => undefined);
      }
    }
  });

  it('cancels, rejects a wrong password, and imports an encrypted file from the actual parent entry', async () => {
    await browser.setWindowSize(700, 560);
    await openConnectionsWorkspace();
    const viewport = await browser.execute(() => ({
      width: window.innerWidth,
      height: window.innerHeight,
      dark: document.documentElement.classList.contains('dark'),
    }));
    expect(viewport.dark).toBe(true);
    expect(viewport.width).toBeLessThan(960);
    expect(await getConnectionIds()).toEqual(baselineIds);

    const { dialog, triggerId } = await openImportDialog();
    const dialogRect = await browser.execute(() => {
      const element = document.querySelector<HTMLElement>('div[role="dialog"][aria-modal="true"]');
      if (!element) return null;
      const { x, y, width, height } = element.getBoundingClientRect();
      return { x, y, width, height };
    });
    if (!dialogRect) throw new Error('Connection import dialog geometry is missing');
    expect(dialogRect.x).toBeGreaterThanOrEqual(0);
    expect(dialogRect.y).toBeGreaterThanOrEqual(0);
    expect(dialogRect.x + dialogRect.width).toBeLessThanOrEqual(viewport.width);
    expect(dialogRect.y + dialogRect.height).toBeLessThanOrEqual(viewport.height);
    const screenshotPath =
      process.env.DATAZEN_E2E_R06_DARK_SCREENSHOT ||
      path.join(process.env.TMPDIR ?? '/tmp', 'r06-connection-share-dark-narrow.png');
    await browser.saveScreenshot(screenshotPath);

    await invokeBackend('test_inject_dialog_result', { result: { canceled: true } });
    await clickDialogPrimary(dialog);
    await browser.waitUntil(
      async () => (await dialog.isExisting()) && (await dialog.isDisplayed()),
      {
        timeout: 3000,
        timeoutMsg: 'Cancelled file selection closed the connection import dialog',
      },
    );
    expect(await $('[data-testid="import-selected-file"]').isExisting()).toBe(false);
    expect(await getConnectionIds()).toEqual(baselineIds);
    await browser.keys('Escape');
    await browser.waitUntil(async () => !(await dialog.isExisting()), {
      timeout: 3000,
      timeoutMsg: 'Escape did not close the connection import dialog',
    });
    await expectTriggerFocus(triggerId);

    const wrong = await openImportDialog();
    await invokeBackend('test_inject_dialog_result', { result: { path: archivePath } });
    await clickDialogPrimary(wrong.dialog);
    const selected = await $('[data-testid="import-selected-file"]');
    await selected.waitForDisplayed({ timeout: 5000 });
    expect(await selected.getText()).toBe(path.basename(archivePath));
    await wrong.dialog.$('input[type="password"]').setValue('incorrect-fixture-password');
    await clickDialogPrimary(wrong.dialog);
    await browser.waitUntil(
      async () => {
        const dialogs = await $$('div[role="dialog"][aria-modal="true"]');
        return dialogs.length === 1 && (await dialogs[0]!.getText()).includes('解密失败');
      },
      { timeout: 10000, timeoutMsg: 'Wrong password did not surface the decryption error dialog' },
    );
    const errorDialog = await $('div[role="dialog"][aria-modal="true"]');
    expect(await errorDialog.getText()).toContain('解密失败');
    expect(await getConnectionIds()).toEqual(baselineIds);
    await $('[data-testid="result-message-ok"]').click();
    await expectTriggerFocus(wrong.triggerId);

    const valid = await openImportDialog();
    await invokeBackend('test_inject_dialog_result', { result: { path: archivePath } });
    await clickDialogPrimary(valid.dialog);
    await (await $('[data-testid="import-selected-file"]')).waitForDisplayed({ timeout: 5000 });
    await valid.dialog.$('input[type="password"]').setValue(password);
    await clickDialogPrimary(valid.dialog);
    await browser.waitUntil(
      async () => {
        const dialogs = await $$('div[role="dialog"][aria-modal="true"]');
        return dialogs.length === 1 && (await dialogs[0]!.getText()).includes('导入 3 个新连接');
      },
      {
        timeout: 10000,
        timeoutMsg: 'Encrypted import did not report all three synthetic connections',
      },
    );
    expect(await getConnectionIds()).toEqual([...baselineIds, ...fixtureIds].sort());
    await $('[data-testid="result-message-ok"]').click();
    await expectTriggerFocus(valid.triggerId);
    expect(await valid.entry.isDisplayed()).toBe(true);
  });
});
