import { $, browser, expect } from '@wdio/globals';
import { execFileSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import {
  connectSeededPgInWorkspace,
  invokeBackend,
  openQueryTab,
  setEditorContent,
} from '../helpers.js';

const stop = '[data-testid="editor-stop-button"]';
const cancel = '[data-testid="confirm-dialog-cancel"]';
const marker = 'e2e_main_close_' + randomUUID().replaceAll('-', '');

function activeQueries(): number {
  const sql = `SELECT count(*) FROM pg_stat_activity
    WHERE pid <> pg_backend_pid() AND state = 'active'
      AND query LIKE '%/* ${marker} */%';`;
  const result = execFileSync(
    'psql',
    [
      '-XAt',
      '-v',
      'ON_ERROR_STOP=1',
      '-h',
      process.env.E2E_PG_HOST || '127.0.0.1',
      '-p',
      process.env.E2E_PG_PORT || '5432',
      '-U',
      process.env.E2E_PG_USER || 'postgres',
      '-d',
      process.env.E2E_PG_DB || 'postgres',
      '-c',
      sql,
    ],
    {
      encoding: 'utf8',
      env: { ...process.env, PGPASSWORD: process.env.E2E_PG_PASSWORD ?? '' },
    },
  );
  return Number(result.trim());
}

async function ensureRealMainWindow(): Promise<void> {
  const labels = await invokeBackend<string[]>('plugin:window|get_all_windows');
  if (labels.length === 1 && labels[0] === 'onboarding') {
    // The global WDIO hook saves completed settings. A fresh process can
    // still be displaying its original wizard-labelled webview.
    const wizard = await browser.getWindowHandle();
    await browser.execute(() => {
      const tauri = (
        window as unknown as {
          __TAURI_INTERNALS__: { invoke(command: string): Promise<unknown> };
        }
      ).__TAURI_INTERNALS__;
      void tauri.invoke('onboarding_complete');
    });
    await browser.waitUntil(
      async () => {
        const main = (await browser.getWindowHandles()).find((handle) => handle !== wizard);
        if (!main) return false;
        await browser.switchToWindow(main);
        return (await invokeBackend<string[]>('plugin:window|get_all_windows')).includes('main');
      },
      { timeoutMsg: 'The completed wizard did not create a real main window' },
    );
  }
  expect(await invokeBackend<string[]>('plugin:window|get_all_windows')).toEqual(['main']);
}

describe('Main window close with a running query', () => {
  it('keeps the exact PostgreSQL statement and tab when the keyboard dismisses the prompt', async () => {
    await ensureRealMainWindow();
    await connectSeededPgInWorkspace();
    await openQueryTab();
    await setEditorContent(`SELECT pg_sleep(45) /* ${marker} */`);
    await browser.execute(() =>
      document.querySelector<HTMLElement>('[data-testid="editor-execute-button"]')?.click(),
    );
    await $(stop).waitForEnabled();
    await browser.waitUntil(() => activeQueries() === 1);
    try {
      const editor = '.cm-content[contenteditable="true"]';
      const focusEditor = await browser.execute((selector) => {
        const node = document.querySelector<HTMLElement>(selector);
        node?.focus();
        return node !== null && document.activeElement === node;
      }, editor);
      expect(focusEditor).toBe(true);
      await invokeBackend('plugin:window|close', { label: 'main' });
      await $(cancel).waitForDisplayed();
      const layout = await browser.execute((cancelSelector) => {
        const cancelButton = document.querySelector(cancelSelector);
        const dialog = cancelButton?.closest('[role="dialog"]');
        const confirmButton = dialog?.querySelector('[data-testid="confirm-dialog-ok"]');
        if (!dialog || !cancelButton || !confirmButton) return false;
        const box = dialog.getBoundingClientRect();
        const cancelRect = cancelButton.getBoundingClientRect();
        const confirmRect = confirmButton.getBoundingClientRect();
        return (
          (dialog.textContent?.includes('pg_sleep(45)') ?? false) &&
          box.left >= 0 &&
          box.right <= innerWidth &&
          box.top >= 0 &&
          box.bottom <= innerHeight &&
          Math.abs(box.left + box.width / 2 - innerWidth / 2) < 2 &&
          cancelRect.left < confirmRect.left &&
          Math.abs(cancelRect.top - confirmRect.top) < 1
        );
      }, cancel);
      expect(layout).toBe(true);
      expect(activeQueries()).toBe(1);

      await browser.execute((selector) => {
        document
          .querySelector(selector)
          ?.dispatchEvent(
            new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }),
          );
      }, cancel);
      await $(cancel).waitForExist({ reverse: true });
      await browser.waitUntil(
        () =>
          browser.execute((selector) => document.activeElement?.matches(selector) ?? false, editor),
        {
          timeoutMsg: 'Dismissal did not restore focus to the SQL editor',
        },
      );
      await $(stop).waitForEnabled();
      expect(activeQueries()).toBe(1);
    } finally {
      await browser.execute(
        (selector) => document.querySelector<HTMLElement>(selector)?.click(),
        stop,
      );
      await browser.waitUntil(() => activeQueries() === 0);
    }
  });
});
