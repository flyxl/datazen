import { execFileSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { expect, browser, $ } from '@wdio/globals';
import { closeWorkspacePanels } from '../lib/testDataLifecycle.js';
import {
  clickCardConnectButton,
  clickNavigatorRefresh,
  clickTableInSidebar,
  confirmWebDialog,
  dismissConfirmDialogIfOpen,
  E2E_PG_CONNECTION_ID,
  emitCrossWindowEvent,
  invokeBackend,
  openConnectionsWorkspace,
  setConfirmOnDelete,
  switchSubTab,
  waitForConnectionToolbar,
  waitForTableInSidebar,
} from '../helpers.js';

type HostSettings = Record<string, unknown> & { confirmOnDelete?: boolean };

const relation = `_e2e_delete_confirm_${randomUUID().replaceAll('-', '')}`;
let workerDatabase: string | undefined;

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

describe('Settings Delete Confirmation Light (React/Tauri headless)', () => {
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
    await setConfirmOnDelete(false);
    psql(`CREATE TABLE public.${relation} (id integer PRIMARY KEY)`);
    psql(`INSERT INTO public.${relation} VALUES (1)`);
    await openConnectionsWorkspace();
    expect(await clickCardConnectButton()).toBe(true);
    await waitForConnectionToolbar();
    await clickNavigatorRefresh();
    await waitForTableInSidebar(relation);
    await clickTableInSidebar(relation);
    await switchSubTab('data');
  });

  after(async () => {
    try {
      await dismissConfirmDialogIfOpen(1000);
      const rollback = await $('[data-testid="pending-rollback"]');
      if (await rollback.isDisplayed().catch(() => false)) await rollback.click();
      await closeWorkspacePanels(browser);
    } catch {
      // Preserve cleanup of the isolated database fixture if the UI already closed.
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

  it('skips the delete prompt but keeps explicit commit confirmation', async () => {
    const selected = await browser.execute(() => {
      const row = Array.from(document.querySelectorAll<HTMLElement>('[data-dt-row-view="0"]')).find(
        (element) => element.offsetParent !== null,
      );
      const button = row?.querySelector<HTMLButtonElement>('button[title]');
      button?.click();
      return button !== undefined;
    });
    expect(selected).toBe(true);

    const deleteRows = await $('[data-testid="data-table-delete-rows"]');
    await deleteRows.waitForDisplayed({ timeout: 5000 });
    await deleteRows.click();
    await browser.waitUntil(
      async () => {
        const rowState = await browser.execute(() =>
          Array.from(document.querySelectorAll<HTMLElement>('[data-dt-row-view="0"]'))
            .find((element) => element.offsetParent !== null)
            ?.getAttribute('data-dt-row-state'),
        );
        const confirmButton = await $('[data-testid="confirm-dialog-ok"]');
        return rowState === 'deleted' && !(await confirmButton.isDisplayed().catch(() => false));
      },
      { timeout: 5000, timeoutMsg: 'Delete should be staged without a confirmation dialog' },
    );
    expect(psql(`SELECT count(*) FROM public.${relation}`)).toBe('1');

    const commit = await $('[data-testid="pending-commit"]');
    await commit.waitForDisplayed({ timeout: 5000 });
    await commit.click();
    await confirmWebDialog();
    await browser.waitUntil(async () => psql(`SELECT count(*) FROM public.${relation}`) === '0', {
      timeout: 10000,
      timeoutMsg: 'The confirmed table-data commit did not delete the staged row',
    });
    expect(psql(`SELECT count(*) FROM public.${relation}`)).toBe('0');
  });
});
