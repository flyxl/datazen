import { randomUUID } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { expect, browser, $ } from '@wdio/globals';
import { openConnectionsWorkspace } from '../helpers.js';

interface SavedConnection {
  id: string;
  name: string;
  databaseType: string;
  host: string;
  port: number;
  database: string;
  username: string;
  password: string;
  group?: string;
}

interface HostSettings extends Record<string, unknown> {
  ui?: Record<string, unknown>;
  onboarding?: Record<string, unknown>;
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

async function getConnectionIds(): Promise<string[]> {
  const connections = await invokeBackend<SavedConnection[]>('get_connections');
  return connections.map((connection) => connection.id).sort();
}

async function openDeleteDialog(connectionId: string) {
  const row = await $(`[data-conn-id="${connectionId}"]`);
  await row.waitForDisplayed({ timeout: 10000 });
  await browser.execute((id: string) => {
    const target = document.querySelector<HTMLElement>(`[data-conn-id="${id}"]`);
    if (!target) throw new Error('The saved connection row is not rendered');
    target.dispatchEvent(
      new MouseEvent('contextmenu', {
        bubbles: true,
        cancelable: true,
        button: 2,
        clientX: 32,
        clientY: 32,
      }),
    );
  }, connectionId);
  await browser.pause(250);
  const menuItem = await $('[data-testid="web-context-item-delete-connection"]');
  await menuItem.waitForDisplayed({ timeout: 5000 });
  await menuItem.click();
  const dialog = await $('div[role="dialog"][aria-modal="true"]');
  await dialog.waitForDisplayed({ timeout: 5000 });
  return { row, dialog };
}

async function expectRowFocus(connectionId: string): Promise<void> {
  await browser.waitUntil(
    async () =>
      browser.execute(
        (id: string) => (document.activeElement as HTMLElement | null)?.dataset.connId === id,
        connectionId,
      ),
    {
      timeout: 3000,
      timeoutMsg: `Navigator did not restore focus to saved connection ${connectionId}`,
    },
  );
}

describe('R08 Dark saved connection deletion', () => {
  const suffix = randomUUID();
  const targetId = `r08-dark-target-${suffix}`;
  const decoyId = `r08-dark-decoy-${suffix}`;
  const sharedName = 'Same saved PostgreSQL profile for focused deletion review and exact identity';
  const target: SavedConnection = {
    id: targetId,
    name: sharedName,
    databaseType: 'postgresql',
    host: '127.0.0.1',
    port: 5432,
    database: 'r08_dark_fixture',
    username: 'fixture_user',
    password: '',
    group: 'R08 target fixture',
  };
  const decoy: SavedConnection = {
    ...target,
    id: decoyId,
    group: 'R08 decoy fixture',
  };
  let originalSettings: HostSettings | undefined;
  let originalWindow: { width: number; height: number } | undefined;
  let baselineIds: string[] = [];

  before(async () => {
    await browser.setTimeout({ script: 60000 });
    originalWindow = await browser.getWindowSize();
    originalSettings = await invokeBackend<HostSettings>('get_host_settings');
    const ui = originalSettings.ui ?? {};
    await invokeBackend('save_host_settings', {
      settings: {
        ...originalSettings,
        ui: { ...ui, language: 'zh-CN', themeMode: 'dark' },
        onboarding: { completed: true, version: 1 },
      },
    });
    for (const id of [targetId, decoyId]) {
      const current = await getConnectionIds();
      if (current.includes(id)) await invokeBackend('delete_connection', { id });
    }
    await invokeBackend('save_connection', { config: target });
    await invokeBackend('save_connection', { config: decoy });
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
      for (const id of [targetId, decoyId]) {
        const current = await getConnectionIds();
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

  it('cancels by button and Escape without writes, then confirms the exact target in a narrow dark window', async () => {
    await browser.setWindowSize(1440, 900);
    const first = await openDeleteDialog(targetId);
    const geometry = await browser.execute(() => {
      const dialog = document.querySelector<HTMLElement>('div[role="dialog"][aria-modal="true"]');
      if (!dialog) return null;
      const { x, y, width, height } = dialog.getBoundingClientRect();
      const titleId = dialog.getAttribute('aria-labelledby');
      const title = titleId ? document.getElementById(titleId) : null;
      const message = dialog.querySelector<HTMLElement>('.text-sm.text-fg-secondary');
      const cancel = dialog.querySelector<HTMLElement>('[data-testid="confirm-dialog-cancel"]');
      const confirm = dialog.querySelector<HTMLElement>('[data-testid="confirm-dialog-ok"]');
      if (!title || !message || !cancel || !confirm) return null;
      return {
        width: window.innerWidth,
        height: window.innerHeight,
        rect: { x, y, width, height },
        title: title.getBoundingClientRect().toJSON(),
        message: message.getBoundingClientRect().toJSON(),
        cancel: cancel.getBoundingClientRect().toJSON(),
        confirm: confirm.getBoundingClientRect().toJSON(),
        labels: [cancel.textContent?.trim(), confirm.textContent?.trim()],
      };
    });
    if (!geometry) throw new Error('Delete dialog geometry or actions are missing');
    expect(geometry.rect.x).toBeGreaterThanOrEqual(0);
    expect(geometry.rect.y).toBeGreaterThanOrEqual(0);
    expect(geometry.rect.x + geometry.rect.width).toBeLessThanOrEqual(geometry.width);
    expect(geometry.rect.y + geometry.rect.height).toBeLessThanOrEqual(geometry.height);
    expect(geometry.labels).toEqual(['取消', '确认']);
    expect(geometry.cancel.x).toBeLessThan(geometry.confirm.x);
    expect(await first.dialog.getText()).toContain(sharedName);
    const screenshotDir =
      process.env.DATAZEN_E2E_R08_DARK_DIR ?? path.join(process.env.TMPDIR ?? '/tmp', 'r08-dark');
    fs.mkdirSync(screenshotDir, { recursive: true });
    await browser.saveScreenshot(path.join(screenshotDir, 'delete-dialog-dark-1440x900.png'));
    const layout: Record<string, unknown> = {
      theme: 'dark',
      language: 'zh-CN',
      sharedConnectionName: sharedName,
      wide: geometry,
    };

    await $('[data-testid="confirm-dialog-cancel"]').click();
    await browser.waitUntil(async () => !(await first.dialog.isExisting()), {
      timeout: 3000,
      timeoutMsg: 'Cancel did not close the saved connection delete dialog',
    });
    expect(await getConnectionIds()).toEqual(baselineIds);
    await expectRowFocus(targetId);

    const escaped = await openDeleteDialog(targetId);
    await browser.keys('Escape');
    await browser.waitUntil(async () => !(await escaped.dialog.isExisting()), {
      timeout: 3000,
      timeoutMsg: 'Escape did not close the saved connection delete dialog',
    });
    expect(await getConnectionIds()).toEqual(baselineIds);
    await expectRowFocus(targetId);

    await browser.setWindowSize(640, 480);
    await browser.pause(350);
    const narrow = await openDeleteDialog(targetId);
    const narrowRect = await browser.execute(() => {
      const element = document.querySelector<HTMLElement>('div[role="dialog"][aria-modal="true"]');
      if (!element) return null;
      const { x, y, width, height } = element.getBoundingClientRect();
      return {
        viewportWidth: window.innerWidth,
        viewportHeight: window.innerHeight,
        x,
        y,
        width,
        height,
      };
    });
    if (!narrowRect) throw new Error('Narrow delete dialog geometry is missing');
    expect(narrowRect.x).toBeGreaterThanOrEqual(0);
    expect(narrowRect.y).toBeGreaterThanOrEqual(0);
    expect(narrowRect.x + narrowRect.width).toBeLessThanOrEqual(narrowRect.viewportWidth);
    expect(narrowRect.y + narrowRect.height).toBeLessThanOrEqual(narrowRect.viewportHeight);
    await browser.saveScreenshot(path.join(screenshotDir, 'delete-dialog-dark-640x480.png'));
    layout.narrow = narrowRect;
    fs.writeFileSync(
      path.join(screenshotDir, 'layout.json'),
      `${JSON.stringify(layout, null, 2)}\n`,
    );
    await $('[data-testid="confirm-dialog-ok"]').click();
    await browser.waitUntil(
      async () => {
        const current = await getConnectionIds();
        return !current.includes(targetId) && current.includes(decoyId);
      },
      { timeout: 10000, timeoutMsg: 'Confirming deletion did not remove only the target profile' },
    );
    await browser.waitUntil(async () => !(await narrow.dialog.isExisting()), {
      timeout: 3000,
      timeoutMsg: 'Confirming deletion did not close the dialog',
    });
    const remaining = await getConnectionIds();
    expect(remaining).toEqual(baselineIds.filter((id) => id !== targetId));
    expect(await $(`[data-conn-id="${decoyId}"]`).isDisplayed()).toBe(true);
  });
});
