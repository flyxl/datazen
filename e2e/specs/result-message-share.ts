import { $, browser, expect } from '@wdio/globals';
import { existsSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { injectDialogPath, resetDialogQueue } from '../helpers.js';
import { t } from '../i18n.js';

describe('Connection share result', () => {
  it('renders the shared success dialog for an actual encrypted connection export', async () => {
    const folder = mkdtempSync(join(tmpdir(), 'datazen-r04-share-'));
    const output = join(folder, 'isolated.datazenconnection');
    const result = '[data-testid="result-message-ok"]';
    const toolbar = '[data-testid="navigator-title-row"]';
    const opener = `${toolbar} button[title=${JSON.stringify(t('common.exportConnections'))}]`;
    try {
      await resetDialogQueue();
      await injectDialogPath(output);
      await $(opener).waitForDisplayed();
      await browser.execute((selector) => {
        const button = document.querySelector<HTMLElement>(selector);
        button?.focus();
        button?.click();
      }, opener);
      const inputs = '[role="dialog"] input[type="password"]';
      await $(inputs).waitForDisplayed();
      await browser.execute((selector) => {
        const fields = Array.from(document.querySelectorAll<HTMLInputElement>(selector));
        const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set;
        for (const field of fields) {
          setter?.call(field, 'fixture-only-r04-password');
          field.dispatchEvent(new Event('input', { bubbles: true }));
        }
      }, inputs);
      await browser.waitUntil(() =>
        browser.execute(() => {
          const buttons = Array.from(
            document.querySelectorAll<HTMLButtonElement>('[role="dialog"] button'),
          );
          const submit = buttons.at(-1);
          if (!submit || submit.disabled) return false;
          submit.click();
          return true;
        }),
      );
      await $(result).waitForDisplayed();
      expect(existsSync(output)).toBe(true);
      expect(await $('[data-testid="result-message-copy"]').isExisting()).toBe(false);
      const panel = await browser.execute((selector) => {
        const ok = document.querySelector(selector);
        const dialog = ok?.closest('[role="dialog"]');
        const rect = dialog?.getBoundingClientRect();
        return (
          rect !== undefined &&
          rect.left >= 0 &&
          rect.right <= innerWidth &&
          Math.abs(rect.left + rect.width / 2 - innerWidth / 2) < 2
        );
      }, result);
      expect(panel).toBe(true);
      await browser.execute((selector) => {
        document
          .querySelector(selector)
          ?.dispatchEvent(
            new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }),
          );
      }, result);
      await $(result).waitForExist({ reverse: true });
      await browser.waitUntil(
        () =>
          browser.execute((selector) => document.activeElement?.matches(selector) ?? false, opener),
        { timeoutMsg: 'The result dialog did not return focus to Export Connections' },
      );
    } finally {
      await resetDialogQueue();
      rmSync(folder, { recursive: true, force: true });
    }
  });
});
