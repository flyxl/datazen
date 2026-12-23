import { expect, browser, $ } from '@wdio/globals';
import { t } from '../i18n.js';

async function invokeBackend<T>(cmd: string): Promise<T> {
  const result = await browser.executeAsync((command: string, done: (result: unknown) => void) => {
    (
      window as unknown as {
        __TAURI_INTERNALS__: { invoke: (command: string) => Promise<unknown> };
      }
    ).__TAURI_INTERNALS__
      .invoke(command)
      .then((value: unknown) => done(value))
      .catch((error: unknown) => done({ __error: String(error) }));
  }, cmd);
  if (result && typeof result === 'object' && '__error' in result) {
    throw new Error(String((result as { __error: unknown }).__error));
  }
  return result as T;
}

export async function assertDetailPresentationCancelWithoutWrites(column: string): Promise<void> {
  const before = await invokeBackend<Record<string, unknown>>('get_host_settings');
  await browser.execute((selector: string) => {
    const cell = document.querySelector(selector);
    const row = cell?.closest('[data-dt-row-view]');
    if (!row) throw new Error('Selected table row is not mounted');
    row.dispatchEvent(new MouseEvent('click', { bubbles: true }));
  }, `[data-dt-row="0"][data-dt-col="${column}"]`);
  await browser.pause(300);
  const showDetail = await $(`button[title="${t('detail.show')}"]`);
  await showDetail.waitForClickable({ timeout: 10000 });
  await showDetail.click();

  await $('aside.w-72').waitForDisplayed({ timeout: 10000 });
  const action = await $(`[data-testid="detail-field-presentation-${column}"]`);
  await action.waitForExist({ timeout: 10000 });
  await browser.execute((selector: string) => {
    const button = document.querySelector(selector) as HTMLElement | null;
    if (!button) throw new Error('Detail field presentation action is not mounted');
    button.focus();
    button.click();
  }, `[data-testid="detail-field-presentation-${column}"]`);

  await $('[data-testid="column-presentation-dialog"]').waitForDisplayed({ timeout: 10000 });
  await expect(await $('[data-testid="column-presentation-mode-inherit"]')).toBeDisplayed();
  await browser.keys(['Escape']);
  await browser.waitUntil(
    async () =>
      !(await $('[data-testid="column-presentation-dialog"]')
        .isDisplayed()
        .catch(() => false)),
    { timeout: 5000, timeoutMsg: 'Escape did not dismiss the detail-entry dialog' },
  );
  const focusedTestId = await browser.execute(
    () => document.activeElement?.getAttribute('data-testid') ?? null,
  );
  expect(focusedTestId).toBe(`detail-field-presentation-${column}`);
  const after = await invokeBackend<Record<string, unknown>>('get_host_settings');
  expect(after.valuePresentation).toEqual(before.valuePresentation);
}
