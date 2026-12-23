import { execFileSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { expect, browser } from '@wdio/globals';
import {
  clickCardConnectButton,
  E2E_PG_CONNECTION_ID,
  emitCrossWindowEvent,
  executeSQLChecked,
  invokeBackend,
  openConnectionsWorkspace,
  openQueryTab,
  setAutoCommit,
  setSafeMode,
  waitForConnectionToolbar,
} from '../helpers.js';

type HostSettings = Record<string, unknown> & {
  autoCommit?: boolean;
  safeMode?: boolean;
};

const relation = `_e2e_autocommit_${randomUUID().replaceAll('-', '')}`;
let workerDatabase: string | undefined;
const THEME_MODE = process.env.E2E_THEME_MODE === 'dark' ? 'dark' : 'light';

function psql(sql: string): string {
  const output = execFileSync(
    'psql',
    [
      '--no-psqlrc',
      '-X',
      '-qAt',
      '-h',
      process.env.E2E_PG_HOST || '127.0.0.1',
      '-p',
      process.env.E2E_PG_PORT || '5432',
      '-U',
      process.env.E2E_PG_USER || 'postgres',
      '-d',
      workerDatabase || process.env.E2E_PG_DB || 'datazen_e2e',
      '-v',
      'ON_ERROR_STOP=1',
      '-c',
      sql,
    ],
    {
      encoding: 'utf8',
      timeout: 15000,
      env: { ...process.env, PGPASSWORD: process.env.E2E_PG_PASSWORD || '' },
    },
  );
  return output.trim();
}

async function rowCount(): Promise<string> {
  return psql(`SELECT count(*) FROM public.${relation}`);
}

describe(`Query Auto Commit ${THEME_MODE} (React/Tauri headless)`, () => {
  let mainWindow: string;
  let originalSettings: HostSettings | undefined;

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    originalSettings = await invokeBackend<HostSettings>('get_host_settings');
    const connections =
      await invokeBackend<Array<{ id: string; database?: string }>>('get_connections');
    workerDatabase = connections.find(
      (connection) => connection.id === E2E_PG_CONNECTION_ID,
    )?.database;
    if (!workerDatabase) throw new Error('The seeded PostgreSQL worker database is unavailable');
    const fixtureSettings = {
      ...originalSettings,
      autoCommit: false,
      safeMode: false,
    };
    await invokeBackend('save_host_settings', { settings: fixtureSettings });
    await emitCrossWindowEvent('datazen:settings-changed', fixtureSettings);
    psql(`CREATE TABLE public.${relation} (id integer PRIMARY KEY)`);
    await openConnectionsWorkspace();
    expect(await clickCardConnectButton()).toBe(true);
    await waitForConnectionToolbar();
    await openQueryTab();
  });

  after(async () => {
    try {
      await executeSQLChecked('ROLLBACK');
    } catch {
      // The transaction may already have been committed or the pane may have closed.
    }
    try {
      psql(`DROP TABLE IF EXISTS public.${relation}`);
    } catch {
      // A failed setup may not have created the isolated relation.
    }
    if (originalSettings) {
      await invokeBackend('save_host_settings', { settings: originalSettings }).catch(
        () => undefined,
      );
      await emitCrossWindowEvent('datazen:settings-changed', originalSettings).catch(
        () => undefined,
      );
    }
    await browser.switchToWindow(mainWindow).catch(() => undefined);
  });

  it('keeps writes isolated until commit when off and publishes immediately when on', async () => {
    await setAutoCommit(false);
    await setSafeMode(false);
    await executeSQLChecked(`INSERT INTO public.${relation} VALUES (1)`);
    expect(await rowCount()).toBe('0');

    const commit = await $('[data-testid="query-commit-tx"]');
    await commit.waitForDisplayed({ timeout: 10000 });
    await commit.click();
    await browser.waitUntil(async () => (await rowCount()) === '1', {
      timeout: 10000,
      timeoutMsg: 'React query transaction did not publish the pending row after commit',
    });
    expect(await rowCount()).toBe('1');

    await setAutoCommit(true);
    await openQueryTab();
    await executeSQLChecked(`INSERT INTO public.${relation} VALUES (2)`);
    expect(await rowCount()).toBe('2');
  });
});
