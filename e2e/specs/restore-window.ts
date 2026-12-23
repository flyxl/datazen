import { $, browser, expect } from '@wdio/globals';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { t } from '../i18n.js';
import {
  closeExtraWindows,
  injectDialogCanceled,
  injectDialogPath,
  invokeBackend,
  resetDialogQueue,
  switchToNewWindow,
  withSafeModeOff,
} from '../helpers.js';

const RESTORE_CONNECTION_ID = 'conn_e2e_pg';
const PROBE_TABLE = 'e2e_restore_window_probe';
const UNRELATED_TABLE = 'e2e_restore_window_unrelated';
const START = '[data-testid="backup-start-restore"]';
const CONFIRM = '[data-testid="confirm-dialog-ok"]';

async function click(selector: string): Promise<void> {
  await $(selector).waitForDisplayed();
  const activated = await browser.execute((target) => {
    const button = document.querySelector<HTMLElement>(target);
    if (!button) return false;
    button.click();
    return true;
  }, selector);
  expect(activated).toBe(true);
}

async function clickRestoreConnection(connectionId: string, database: string): Promise<void> {
  await browser.waitUntil(
    () =>
      browser.execute(
        (id, targetDatabase) => {
          const rows = Array.from(
            document.querySelectorAll<HTMLElement>('[data-testid="backup-connection-row"]'),
          );
          return rows.some(
            (row) =>
              row.getAttribute('data-connection-id') === id ||
              row.textContent?.includes(targetDatabase),
          );
        },
        connectionId,
        database,
      ),
    { timeoutMsg: `Restore connection for ${database} did not appear` },
  );
  const activated = await browser.execute(
    (id, targetDatabase) => {
      const rows = Array.from(
        document.querySelectorAll<HTMLElement>('[data-testid="backup-connection-row"]'),
      );
      const exactId = rows.find((row) => row.getAttribute('data-connection-id') === id);
      const exactDatabase = rows.filter((row) => row.textContent?.includes(targetDatabase));
      const row = exactId ?? (exactDatabase.length === 1 ? exactDatabase[0] : undefined);
      if (!row || !row.textContent?.includes(targetDatabase)) return false;
      row.click();
      return true;
    },
    connectionId,
    database,
  );
  expect(activated).toBe(true);
}

async function clickRestoreDatabase(database: string): Promise<void> {
  await browser.waitUntil(
    () =>
      browser.execute((target) => {
        if (
          document.querySelector(`[data-testid="backup-database-row"][data-database="${target}"]`)
        ) {
          return true;
        }
        return Array.from(document.querySelectorAll<HTMLElement>('span')).some((label) => {
          const row = label.parentElement;
          return label.textContent?.trim() === target && row?.className.includes('cursor-pointer');
        });
      }, database),
    { timeoutMsg: `Restore database ${database} did not appear` },
  );
  const activated = await browser.execute((target) => {
    const testRow = document.querySelector<HTMLElement>(
      `[data-testid="backup-database-row"][data-database="${target}"]`,
    );
    const label = Array.from(document.querySelectorAll<HTMLElement>('span')).find(
      (candidate) => candidate.textContent?.trim() === target,
    );
    const row = testRow ?? label?.parentElement;
    if (!row || !row.className.includes('cursor-pointer')) return false;
    row.click();
    return true;
  }, database);
  expect(activated).toBe(true);
}

async function waitForRestoreStatus(text: string): Promise<void> {
  await browser.waitUntil(
    async () =>
      browser.execute(
        (expected) =>
          document
            .querySelector('[data-testid="backup-status"]')
            ?.textContent?.includes(expected) ?? false,
        text,
      ),
    { timeoutMsg: `Restore status did not contain "${text}"` },
  );
}

async function waitForRestoreFocus(): Promise<void> {
  await browser
    .waitUntil(
      () =>
        browser.execute((selector) => {
          const button = document.activeElement;
          if (!(button instanceof HTMLElement) || !button.matches(selector)) return false;
          const style = getComputedStyle(button);
          return (
            style.getPropertyValue('--tw-ring-shadow').includes('2px') &&
            style.getPropertyValue('--tw-ring-offset-width').trim() === '2px' &&
            parseFloat(style.width) >= 120
          );
        }, START),
      { timeoutMsg: 'Restore focus and the visible focus ring did not return to Start Restore' },
    )
    .catch(async (error) => {
      const actual = await browser.execute((selector) => {
        const el = document.querySelector(selector);
        if (!(el instanceof HTMLElement)) return null;
        const style = getComputedStyle(el);
        return {
          focused: document.activeElement === el,
          focusVisible: el.matches(':focus-visible'),
          width: style.width,
          shadow: style.boxShadow,
          ring: style.getPropertyValue('--tw-ring-shadow'),
          offset: style.getPropertyValue('--tw-ring-offset-width'),
          className: el.className,
        };
      }, START);
      throw new Error(String(error) + ': ' + JSON.stringify(actual));
    });
}

function queryFixture(database: string, sql: string): string {
  return execFileSync(
    'psql',
    [
      '-XAt',
      '-v',
      'ON_ERROR_STOP=1',
      '-h',
      process.env.E2E_PG_HOST ?? process.env.PG_HOST ?? '127.0.0.1',
      '-p',
      process.env.E2E_PG_PORT ?? process.env.PG_PORT ?? '5432',
      '-U',
      process.env.E2E_PG_USER ?? process.env.PG_USER ?? 'postgres',
      '-d',
      database,
      '-c',
      sql,
    ],
    {
      encoding: 'utf8',
      env: {
        ...process.env,
        PGPASSWORD: process.env.E2E_PG_PASSWORD ?? process.env.PG_PASSWORD ?? '',
      },
    },
  ).trim();
}

describe('Restore from the desktop window', () => {
  it('confirms its worker database and handles cancellation, failure, and overwrite', async () => {
    const connections =
      await invokeBackend<Array<{ id: string; database?: string }>>('get_connections');
    const database = connections.find(({ id }) => id === RESTORE_CONNECTION_ID)?.database;
    if (!database || !/^e2e_w\d+_\d+_[a-z0-9]+$/.test(database)) {
      throw new Error('Restore must target the isolated worker database');
    }

    const probeIsAbsent = () =>
      queryFixture(database, `SELECT to_regclass('public.${PROBE_TABLE}') IS NULL`) === 't';
    expect(probeIsAbsent()).toBe(true);
    const marker = () => queryFixture(database, `SELECT marker FROM ${PROBE_TABLE}`);
    const directory = mkdtempSync(join(tmpdir(), 'datazen-restore-window-'));
    const valid = join(directory, 'valid.sql');
    const invalid = join(directory, 'invalid.sql');
    const replacement = join(directory, 'replacement.sql');
    const validSql = `CREATE TABLE public.${PROBE_TABLE}(marker text); INSERT INTO public.${PROBE_TABLE} VALUES ('restore-window');\n`;
    const mainWindow = await browser.getWindowHandle();
    try {
      writeFileSync(valid, validSql);
      writeFileSync(
        invalid,
        "INSERT INTO public.e2e_restore_window_missing_table VALUES ('never');\n",
      );
      writeFileSync(
        replacement,
        `CREATE TABLE public.${PROBE_TABLE}(marker text); INSERT INTO public.${PROBE_TABLE} VALUES ('replaced');\n`,
      );
      await resetDialogQueue();
      await invokeBackend('create_sub_window', {
        options: {
          label: 'backup-restore-singleton',
          url: 'window.html?window=backup&mode=restore',
          title: t('common.restoreDatabase'),
          width: 750,
          height: 520,
          center: true,
        },
      });
      const restoreWindow = await switchToNewWindow(mainWindow);
      const dark = process.env.E2E_THEME_MODE !== 'light';
      await browser.waitUntil(() =>
        browser.execute(
          (expected) => document.documentElement.classList.contains('dark') === expected,
          dark,
        ),
      );
      await expect($(START)).toBeDisabled();
      await clickRestoreConnection(RESTORE_CONNECTION_ID, database);
      await clickRestoreDatabase(database);

      const start = $(START);
      const status = $('[data-testid="backup-status"]');
      await start.waitForEnabled();
      await browser.switchToWindow(mainWindow);
      await injectDialogPath(valid);
      await browser.switchToWindow(restoreWindow);
      await click(START);
      await expect($('[role="dialog"]')).toHaveText(expect.stringContaining(`valid.sql →`));
      await expect($('[role="dialog"]')).toHaveText(expect.stringContaining(database));
      if (process.env.DATAZEN_E2E_RESTORE_SCREENSHOT) {
        await browser.saveScreenshot(process.env.DATAZEN_E2E_RESTORE_SCREENSHOT);
      }
      const confirmation = await browser.execute(() => {
        const dialog = document.querySelector<HTMLElement>('[role="dialog"]');
        const message = dialog?.querySelector('p');
        const overwrite = dialog?.querySelector<HTMLInputElement>(
          '[data-testid="backup-restore-overwrite"]',
        );
        const cancel = dialog?.querySelector('[data-testid="confirm-dialog-cancel"]');
        const confirm = dialog?.querySelector('[data-testid="confirm-dialog-ok"]');
        if (!dialog || !message || !overwrite || !cancel || !confirm) return null;
        const panel = dialog.getBoundingClientRect();
        const cancelRect = cancel.getBoundingClientRect();
        const confirmRect = confirm.getBoundingClientRect();
        return {
          contained:
            panel.left >= 0 &&
            panel.top >= 0 &&
            panel.right <= innerWidth &&
            panel.bottom <= innerHeight,
          centered: Math.abs(panel.left + panel.width / 2 - innerWidth / 2) < 2,
          ordered:
            message.getBoundingClientRect().top < overwrite.getBoundingClientRect().top &&
            overwrite.getBoundingClientRect().top < cancelRect.top &&
            cancelRect.left < confirmRect.left &&
            Math.abs(cancelRect.top - confirmRect.top) < 1,
          overwrite: overwrite.checked,
        };
      });
      expect(confirmation).toEqual({
        contained: true,
        centered: true,
        ordered: true,
        overwrite: false,
      });
      await browser.execute(() => {
        document
          .querySelector('[role="dialog"]')
          ?.dispatchEvent(
            new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }),
          );
      });
      await start.waitForEnabled();
      await waitForRestoreFocus();
      await expect(status).not.toExist();
      expect(probeIsAbsent()).toBe(true);

      await browser.switchToWindow(mainWindow);
      await injectDialogCanceled();
      await browser.switchToWindow(restoreWindow);
      await click(START);
      await start.waitForEnabled();
      await waitForRestoreFocus();
      await expect($('[role="dialog"]')).not.toExist();
      await expect(status).not.toExist();
      expect(probeIsAbsent()).toBe(true);

      const restoreFile = async (file: string, overwrite = false, beforeConfirm?: () => void) => {
        await browser.switchToWindow(mainWindow);
        await injectDialogPath(file);
        await browser.switchToWindow(restoreWindow);
        await click(START);
        const replace = $('[data-testid="backup-restore-overwrite"]');
        await expect(replace).not.toBeSelected();
        if (overwrite) await click('[data-testid="backup-restore-overwrite"]');
        beforeConfirm?.();
        await click(CONFIRM);
        await start.waitForEnabled();
        await waitForRestoreFocus();
      };

      await restoreFile(valid);
      await waitForRestoreStatus('safe-mode');
      expect(probeIsAbsent()).toBe(true);

      await browser.switchToWindow(mainWindow);
      await resetDialogQueue();
      await withSafeModeOff(async () => {
        try {
          await restoreFile(valid, false, () =>
            writeFileSync(valid, validSql.replace("'restore-window'", "'changed-after-pick'")),
          );
          await waitForRestoreStatus(t('backup.restoreSuccess'));
          expect(marker()).toBe('restore-window');

          await restoreFile(invalid);
          await waitForRestoreStatus('The restore outcome could not be verified.');
          await expect(status).not.toHaveText(expect.stringContaining('inspect Job'));
          await expect($('[data-testid="backup-progress-log"]')).toHaveText(
            expect.stringContaining('automatic retry is forbidden'),
          );
          const failureLineCount = await browser.execute(() => {
            const message = document.querySelector('[data-testid="backup-status"] .copyable');
            if (!message) return 0;
            return Math.round(
              message.getBoundingClientRect().height /
                parseFloat(getComputedStyle(message).lineHeight),
            );
          });
          expect(failureLineCount).toBe(2);
          expect(marker()).toBe('restore-window');

          queryFixture(
            database,
            `CREATE TABLE public.${UNRELATED_TABLE}(id int); INSERT INTO public.${UNRELATED_TABLE} VALUES (42);`,
          );
          await browser.switchToWindow(mainWindow);
          await injectDialogPath(replacement);
          await browser.switchToWindow(restoreWindow);
          await click(START);
          await click('[data-testid="confirm-dialog-cancel"]');
          await start.waitForEnabled();
          expect(marker()).toBe('restore-window');

          await restoreFile(replacement);
          await waitForRestoreStatus('The restore outcome could not be verified.');
          expect(marker()).toBe('restore-window');

          await restoreFile(replacement, true);
          await waitForRestoreStatus(t('backup.restoreSuccess'));
          expect(marker()).toBe('replaced');
          expect(queryFixture(database, `SELECT id FROM public.${UNRELATED_TABLE}`)).toBe('42');
        } finally {
          await browser.switchToWindow(mainWindow);
        }
      });
    } finally {
      rmSync(directory, { recursive: true, force: true });
      await closeExtraWindows(mainWindow);
      await browser.switchToWindow(mainWindow);
      await resetDialogQueue();
    }
  });
});
