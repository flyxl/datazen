import { expect, browser, $, $$ } from '@wdio/globals';
import { execFileSync } from 'node:child_process';
import { captureDataTransferTerminalParity } from './journeys/dataTransferTerminalParity.js';
import {
  closeExtraWindows,
  clickTransferNext,
  invokeBackend,
  openDataTransferWindow,
  selectDzOptionInWrap,
} from '../helpers.js';

type SqlRow = Record<string, string | number | null>;

const STAMP = Date.now().toString(36);
const TABLE = `rune_failure_${STAMP}`;
const REJECT_FUNCTION = `${TABLE}_reject`;
const SOURCE_ID = `transfer_failure_source_${STAMP}`;
const TARGET_ID = `transfer_failure_target_${STAMP}`;
const SOURCE_NAME = `Transfer Failure Source ${STAMP}`;
const TARGET_NAME = `Transfer Failure Target ${STAMP}`;
const SOURCE_DATABASE = process.env.E2E_PG_DB || 'datazen_e2e';
const TARGET_DATABASE = process.env.E2E_PG_SECONDARY_DB || 'datazen_e2e_alt';

function independentQuery(database: string, sql: string): string {
  return execFileSync(
    'psql',
    [
      '-X',
      '-qAt',
      '-v',
      'ON_ERROR_STOP=1',
      '-h',
      process.env.E2E_PG_HOST || '127.0.0.1',
      '-p',
      String(Number(process.env.E2E_PG_PORT) || 5432),
      '-U',
      process.env.E2E_PG_USER || 'postgres',
      '-d',
      database,
      '-c',
      sql,
    ],
    {
      encoding: 'utf8',
      env: { ...process.env, PGPASSWORD: process.env.E2E_PG_PASSWORD || '' },
    },
  ).trim();
}

function connectionConfig(id: string, name: string, database: string, readOnly: boolean) {
  return {
    id,
    name,
    databaseType: 'postgresql',
    host: process.env.E2E_PG_HOST || '127.0.0.1',
    port: Number(process.env.E2E_PG_PORT) || 5432,
    username: process.env.E2E_PG_USER || 'postgres',
    password: process.env.E2E_PG_PASSWORD || '',
    database,
    sslMode: 'disable',
    readOnly,
  };
}

function tableRows(database: string): SqlRow[] {
  const output = independentQuery(
    database,
    `SELECT COALESCE(json_agg(to_jsonb(row_data) ORDER BY id), '[]'::json)::text
     FROM (SELECT * FROM public.${TABLE}) AS row_data`,
  );
  return JSON.parse(output) as SqlRow[];
}

function tableExists(database: string): boolean {
  return (
    independentQuery(
      database,
      `SELECT EXISTS (SELECT 1 FROM information_schema.tables
       WHERE table_schema = 'public' AND table_name = '${TABLE}')`,
    ) === 't'
  );
}

describe('Data Transfer failed PostgreSQL write', () => {
  it('shows Not applied and keeps the target unchanged after a rejected write', async () => {
    if (!['127.0.0.1', 'localhost', '::1'].includes(process.env.E2E_PG_HOST || '127.0.0.1')) {
      throw new Error('This failure journey requires an isolated loopback PostgreSQL host');
    }
    if (tableExists(SOURCE_DATABASE) || tableExists(TARGET_DATABASE)) {
      throw new Error(`Refusing to overwrite an existing transfer fixture ${TABLE}`);
    }

    let sourceCreated = false;
    let targetCreated = false;
    let mainWindow: string | undefined;
    try {
      sourceCreated = true;
      independentQuery(
        SOURCE_DATABASE,
        `CREATE TABLE public.${TABLE} (id INTEGER PRIMARY KEY, label TEXT NOT NULL);
         INSERT INTO public.${TABLE} VALUES (1, 'fixture-one'), (2, 'fixture-two')`,
      );
      targetCreated = true;
      independentQuery(
        TARGET_DATABASE,
        `CREATE TABLE public.${TABLE} (id INTEGER PRIMARY KEY, label TEXT NOT NULL);
         INSERT INTO public.${TABLE} VALUES (8, 'preserve-me');
         CREATE FUNCTION public.${REJECT_FUNCTION}() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
           IF NEW.id = 2 THEN
             RAISE EXCEPTION 'rune transfer fixture rejection' USING ERRCODE = '23514';
           END IF;
           RETURN NEW;
         END $$;
         CREATE TRIGGER ${REJECT_FUNCTION} BEFORE INSERT ON public.${TABLE}
         FOR EACH ROW EXECUTE FUNCTION public.${REJECT_FUNCTION}()`,
      );
      const sourceBefore = tableRows(SOURCE_DATABASE);
      const targetBefore = tableRows(TARGET_DATABASE);
      expect(sourceBefore).toEqual([
        { id: 1, label: 'fixture-one' },
        { id: 2, label: 'fixture-two' },
      ]);
      expect(targetBefore).toEqual([{ id: 8, label: 'preserve-me' }]);

      mainWindow = await browser.getWindowHandle();
      await invokeBackend('save_connection', {
        config: connectionConfig(SOURCE_ID, SOURCE_NAME, SOURCE_DATABASE, true),
      });
      await invokeBackend('save_connection', {
        config: connectionConfig(TARGET_ID, TARGET_NAME, TARGET_DATABASE, false),
      });
      const settings = await invokeBackend<Record<string, unknown>>('get_host_settings');
      await invokeBackend('save_host_settings', { settings: { ...settings, language: 'en' } });
      await browser.pause(350);
      await openDataTransferWindow();
      await browser.setWindowSize(1000, 720);
      await selectDzOptionInWrap('data-transfer-source', SOURCE_NAME);
      await selectDzOptionInWrap('data-transfer-target', TARGET_NAME);
      await clickTransferNext();
      await $('[data-testid="data-transfer-mode-data"]').click();
      await clickTransferNext();

      await browser.waitUntil(
        async () => {
          const rows = await $$('[data-testid="data-transfer-table-row"]');
          return (await rows.length) > 0;
        },
        { timeout: 30000, timeoutMsg: 'Isolated transfer tables did not load' },
      );
      const selection = await browser.execute((fixture: string) => {
        const rows = Array.from(
          document.querySelectorAll('[data-testid="data-transfer-table-row"]'),
        );
        let matched = 0;
        for (const row of rows) {
          const checkbox = row.querySelector('input[type="checkbox"]') as HTMLInputElement | null;
          if (!checkbox) continue;
          const shouldSelect = row.textContent?.includes(fixture) ?? false;
          if (shouldSelect) matched += 1;
          if (checkbox.checked !== shouldSelect) checkbox.click();
        }
        const selected = rows.filter((row) => {
          const checkbox = row.querySelector('input[type="checkbox"]') as HTMLInputElement | null;
          return checkbox?.checked ?? false;
        }).length;
        return { matched, selected };
      }, TABLE);
      expect(selection).toEqual({ matched: 1, selected: 1 });
      await clickTransferNext();

      const targetTable = await $('[data-testid="data-transfer-target-table-input"]');
      await targetTable.setValue(TABLE);
      await (await $('[data-testid="data-transfer-mapping-table-item"]')).click();
      await $('[data-testid="data-transfer-auto-match"]').click();
      await browser.waitUntil(
        async () => (await $('[data-testid="data-transfer-next"]').isEnabled()) === true,
        { timeout: 30000, timeoutMsg: 'The isolated table mapping did not become executable' },
      );
      await clickTransferNext();
      await $('[data-testid="data-transfer-preview"]').waitForDisplayed({ timeout: 90000 });
      // Insert is non-destructive and starts directly; only truncate/drop
      // modes add a second destructive-operation confirmation.
      await $('[data-testid="data-transfer-execute"]').click();

      const result = await $('[data-testid="data-transfer-result"]');
      await result.waitForDisplayed({ timeout: 90000 });
      await browser.waitUntil(
        async () => (await result.getAttribute('data-verdict-severity')) !== 'active',
        { timeout: 90000, timeoutMsg: 'Rejected PostgreSQL write did not settle' },
      );
      expect(await result.getAttribute('data-verdict-severity')).toBe('failed');
      expect(await result.getAttribute('data-completed')).toBe('false');
      await expect($('[data-testid="data-transfer-job-verdict-status"]')).toHaveText('Not applied');
      await expect($('[data-testid="data-transfer-job-boundaries-empty"]')).toBeDisplayed();
      const geometry = await captureDataTransferTerminalParity(browser, 'react-transfer-failure');
      expect(geometry.viewport).toEqual([1000, 720]);
      expect(geometry.window).toEqual([0, 0, 1000, 720]);
      // The Native Runtime parity probe uses this persisted failure shape and
      // asserts the same terminal rectangles at this viewport. Keep these
      // exact values so regressions in either implementation remain visible.
      expect(geometry.result).toEqual([188, 121, 624, 296]);
      expect(geometry.verdict).toEqual([188, 121, 624, 296]);
      expect(geometry.status).toEqual([213, 146, 574, 24]);
      expect(geometry.cancel).toEqual([213, 182, 574, 20]);
      expect(geometry.progress).toEqual([213, 214, 574, 20]);
      expect(geometry.rows).toEqual([213, 246, 574, 20]);
      expect(geometry.boundariesEmpty).toEqual([213, 278, 574, 20]);
      expect(geometry.boundaries).toBeNull();
      expect(geometry.recoveryVerdict).not.toBeNull();
      expect(geometry.recoveryReason).not.toBeNull();
      expect(geometry.error).not.toBeNull();
      expect(tableRows(SOURCE_DATABASE)).toEqual(sourceBefore);
      expect(tableRows(TARGET_DATABASE)).toEqual(targetBefore);
    } finally {
      if (mainWindow) {
        await closeExtraWindows(mainWindow).catch(() => undefined);
        await browser.switchToWindow(mainWindow).catch(() => undefined);
      }
      await invokeBackend('delete_connection', { id: SOURCE_ID }).catch(() => undefined);
      await invokeBackend('delete_connection', { id: TARGET_ID }).catch(() => undefined);
      if (targetCreated) {
        independentQuery(TARGET_DATABASE, `DROP TABLE IF EXISTS public.${TABLE} CASCADE`);
        independentQuery(
          TARGET_DATABASE,
          `DROP FUNCTION IF EXISTS public.${REJECT_FUNCTION}() CASCADE`,
        );
      }
      if (sourceCreated) independentQuery(SOURCE_DATABASE, `DROP TABLE IF EXISTS public.${TABLE}`);
    }
  });
});
