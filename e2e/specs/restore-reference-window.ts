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

const CONNECTION_ID = 'conn_e2e_pg';
const PROBE_TABLE = 'e2e_restore_reference_probe';
const START = '[data-testid="backup-start-restore"]';
const CONFIRM = '[data-testid="confirm-dialog-ok"]';
const CANCEL = '[data-testid="confirm-dialog-cancel"]';
const describeReference = process.env.E2E_RESTORE_REFERENCE === '1' ? describe : describe.skip;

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

async function click(selector: string): Promise<void> {
  await $(selector).waitForDisplayed();
  const clicked = await browser.execute((target) => {
    const element = document.querySelector<HTMLElement>(target);
    element?.click();
    return Boolean(element);
  }, selector);
  expect(clicked).toBe(true);
}

async function waitForRestoreFocus(): Promise<void> {
  await browser.waitUntil(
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
  );
}

async function selectTarget(database: string): Promise<void> {
  await browser.waitUntil(
    () =>
      browser.execute(
        (target) =>
          Array.from(
            document.querySelectorAll<HTMLElement>('[data-testid="backup-connection-row"]'),
          ).some((row) => row.textContent?.includes(target)),
        database,
      ),
    { timeoutMsg: 'React Restore connection did not load' },
  );
  await $('[data-testid="backup-connection-row"]').click();

  await browser.waitUntil(
    () =>
      browser.execute(
        (target) =>
          Array.from(document.querySelectorAll<HTMLElement>('span')).some(
            (label) =>
              label.textContent?.trim() === target &&
              label.parentElement?.className.includes('cursor-pointer'),
          ),
        database,
      ),
    { timeoutMsg: `React Restore database ${database} did not load` },
  );
  const selected = await browser.execute((target) => {
    const label = Array.from(document.querySelectorAll<HTMLElement>('span')).find(
      (candidate) => candidate.textContent?.trim() === target,
    );
    const row = label?.parentElement;
    row?.click();
    return Boolean(row?.className.includes('cursor-pointer'));
  }, database);
  expect(selected).toBe(true);
  await $(START).waitForEnabled();
}

async function chooseRestoreFile(
  mainWindow: string,
  restoreWindow: string,
  file: string,
): Promise<void> {
  await browser.switchToWindow(mainWindow);
  await injectDialogPath(file);
  await browser.switchToWindow(restoreWindow);
  await click(START);
  await browser.waitUntil(
    () =>
      browser.execute(
        (selector) =>
          Boolean(document.querySelector('[role="dialog"]')) ||
          Boolean(document.querySelector<HTMLButtonElement>(selector)?.disabled),
        START,
      ),
    { timeoutMsg: 'React Restore did not request overwrite confirmation or open the file picker' },
  );
  if (
    await $('[role="dialog"]')
      .isDisplayed()
      .catch(() => false)
  ) {
    await click(CONFIRM);
    await $(START).waitForEnabled();
    await waitForRestoreFocus();
  }
}

describeReference('React/Tauri Restore comparison on an isolated PostgreSQL worker', () => {
  it('covers file cancel, SQL failure, success, and overwrite-confirm cancel', async () => {
    const profiles =
      await invokeBackend<Array<{ id: string; database?: string }>>('get_connections');
    const database = profiles.find(({ id }) => id === CONNECTION_ID)?.database;
    if (!database || !/^e2e_w\d+_\d+_[a-z0-9]+$/.test(database)) {
      throw new Error('React Restore must target its isolated worker database');
    }
    expect(queryFixture(database, `SELECT to_regclass('public.${PROBE_TABLE}') IS NULL`)).toBe('t');

    const directory = mkdtempSync(join(tmpdir(), 'datazen-react-restore-'));
    const valid = join(directory, 'valid.sql');
    const invalid = join(directory, 'invalid.sql');
    const replacement = join(directory, 'replacement.sql');
    const sql = `CREATE TABLE public.${PROBE_TABLE}(marker text); INSERT INTO public.${PROBE_TABLE} VALUES ('react-restore');\n`;
    const mainWindow = await browser.getWindowHandle();
    try {
      writeFileSync(valid, sql);
      writeFileSync(invalid, `INSERT INTO public.${PROBE_TABLE}_missing VALUES ('never');\n`);
      writeFileSync(replacement, sql.replace('react-restore', 'must-not-apply'));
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
      await selectTarget(database);

      await browser.switchToWindow(mainWindow);
      await injectDialogPath(replacement);
      await browser.switchToWindow(restoreWindow);
      await click(START);
      await $('[role="dialog"]').waitForDisplayed();
      await click(CANCEL);
      await $(START).waitForEnabled();
      await waitForRestoreFocus();
      expect(queryFixture(database, `SELECT to_regclass('public.${PROBE_TABLE}') IS NULL`)).toBe(
        't',
      );

      await browser.switchToWindow(mainWindow);
      await injectDialogCanceled();
      await browser.switchToWindow(restoreWindow);
      await click(START);
      await $(START).waitForEnabled();
      await waitForRestoreFocus();
      await expect($('[role="dialog"]')).not.toExist();
      expect(queryFixture(database, `SELECT to_regclass('public.${PROBE_TABLE}') IS NULL`)).toBe(
        't',
      );

      await withSafeModeOff(async () => {
        await chooseRestoreFile(mainWindow, restoreWindow, invalid);
        await browser.waitUntil(
          () =>
            browser.execute(() =>
              Boolean(document.querySelector('[data-testid="backup-status"]')?.textContent),
            ),
          { timeoutMsg: 'React Restore SQL failure did not reach a terminal status' },
        );
        await $(START).waitForEnabled();
        const failedStatus = await browser.$('[data-testid="backup-status"]').getText();
        expect(failedStatus.toLowerCase()).not.toContain('completed');
        expect(queryFixture(database, `SELECT to_regclass('public.${PROBE_TABLE}') IS NULL`)).toBe(
          't',
        );

        await chooseRestoreFile(mainWindow, restoreWindow, valid);
        await browser.waitUntil(
          () =>
            browser.execute(
              (success) =>
                document
                  .querySelector('[data-testid="backup-status"]')
                  ?.textContent?.includes(success) ?? false,
              t('backup.restoreSuccess'),
            ),
          { timeoutMsg: 'React Restore success did not reach its terminal status' },
        );
        expect(queryFixture(database, `SELECT marker FROM public.${PROBE_TABLE}`)).toBe(
          'react-restore',
        );

        await browser.switchToWindow(mainWindow);
        await injectDialogPath(replacement);
        await browser.switchToWindow(restoreWindow);
        await click(START);
        await $('[role="dialog"]').waitForDisplayed();
        await click(CANCEL);
        await $(START).waitForEnabled();
        await waitForRestoreFocus();
        expect(queryFixture(database, `SELECT marker FROM public.${PROBE_TABLE}`)).toBe(
          'react-restore',
        );
        await resetDialogQueue();
      });
    } finally {
      rmSync(directory, { recursive: true, force: true });
      await browser.switchToWindow(mainWindow);
      await closeExtraWindows(mainWindow);
      await resetDialogQueue();
    }
  });
});
