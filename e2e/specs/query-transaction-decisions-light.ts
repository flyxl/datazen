import { execFileSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { expect, browser, $ } from '@wdio/globals';
import {
  clickCardConnectButton,
  closeExtraWindows,
  invokeBackend,
  openConnectionsWorkspace,
  openQueryTab,
  setEditorContent,
  waitForConnectionToolbar,
} from '../helpers.js';

const THEME_MODE = process.env.E2E_THEME_MODE === 'dark' ? 'dark' : 'light';
const nonce = randomUUID().replaceAll('-', '').slice(0, 12);
const connectionId = `rune_query_tx_${nonce}`;
const connectionName = `Rune Query Tx ${nonce}`;
const relation = `public._rune_query_tx_${nonce}`;
const applicationName = `rune-query-tx-${nonce}`;
const artifactDirectory = process.env.DATAZEN_QUERY_TX_PARITY_DIR;
const postgres = {
  host: process.env.E2E_PG_HOST || '127.0.0.1',
  port: process.env.E2E_PG_PORT || '5432',
  user: process.env.E2E_PG_USER || 'postgres',
  database: process.env.E2E_PG_DB || 'datazen_e2e',
  password: process.env.E2E_PG_PASSWORD || '',
};

type HostSettings = Record<string, unknown> & {
  theme?: Record<string, unknown>;
};

type DialogMetrics = {
  viewport: { width: number; height: number };
  dialog: number[] | null;
  title: number[] | null;
  body: number[] | null;
  footer: number[] | null;
  buttons: Array<{ label: string; rect: number[] }>;
  activeLabel: string;
};

function psql(sql: string): string {
  return execFileSync(
    'psql',
    [
      '--no-psqlrc',
      '-X',
      '-qAt',
      '-h',
      postgres.host,
      '-p',
      postgres.port,
      '-U',
      postgres.user,
      '-d',
      postgres.database,
      '-v',
      'ON_ERROR_STOP=1',
      '-c',
      sql,
    ],
    {
      encoding: 'utf8',
      timeout: 15000,
      env: { ...process.env, PGPASSWORD: postgres.password },
    },
  ).trim();
}

function rowCount(): string {
  return psql(`SELECT count(*) FROM ${relation};`);
}

function backendState(): string {
  return psql(
    `SELECT coalesce((SELECT state FROM pg_stat_activity ` +
      `WHERE application_name='${applicationName}' ORDER BY backend_start DESC LIMIT 1), 'absent');`,
  );
}

describe(`Query transaction decisions ${THEME_MODE} (React/Tauri headless)`, () => {
  let mainWindow: string;
  let originalSettings: HostSettings | undefined;

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    originalSettings = await invokeBackend<HostSettings>('get_host_settings');
    const theme = originalSettings.theme ?? {};
    await invokeBackend('save_host_settings', {
      settings: {
        ...originalSettings,
        language: 'en',
        autoCommit: true,
        safeMode: false,
        theme: { ...theme, mode: THEME_MODE, packId: null },
      },
    });
    await invokeBackend('save_connection', {
      config: {
        id: connectionId,
        name: connectionName,
        databaseType: 'postgresql',
        host: postgres.host,
        port: Number(postgres.port),
        username: postgres.user,
        password: postgres.password,
        database: postgres.database,
        group: 'E2E',
        sslMode: 'disable',
        readOnly: false,
      },
    });
    psql(`CREATE TABLE ${relation} (id integer PRIMARY KEY);`);
    await browser.execute(() => location.reload());
    await openConnectionsWorkspace();
    expect(await clickCardConnectButton(connectionName)).toBe(true);
    await waitForConnectionToolbar();
    await openQueryTab();
    await setEditorContent(`SET application_name = '${applicationName}';`);
    await (await $('[data-testid="editor-execute-button"]')).click();
    await browser.waitUntil(async () => backendState() === 'idle', {
      timeout: 10000,
      timeoutMsg: 'PostgreSQL query session did not become idle after setting its test marker',
    });
  });

  after(async () => {
    await closeExtraWindows(mainWindow).catch(() => {});
    try {
      psql(
        `SELECT pg_terminate_backend(pid) FROM pg_stat_activity ` +
          `WHERE application_name='${applicationName}' AND pid <> pg_backend_pid();`,
      );
    } catch {
      // A failed setup may not have established the isolated app session.
    }
    try {
      psql(`DROP TABLE IF EXISTS ${relation};`);
    } catch {
      // A failed setup may not have created the isolated relation.
    }
    await invokeBackend('delete_connection', { id: connectionId }).catch(() => undefined);
    if (originalSettings) {
      await invokeBackend('save_host_settings', { settings: originalSettings }).catch(
        () => undefined,
      );
    }
    await browser.execute(() => location.reload()).catch(() => undefined);
  });

  async function runSql(sql: string): Promise<void> {
    await setEditorContent(sql);
    await dispatchKey('Enter', { metaKey: true });
  }

  async function waitForDialog(title: string) {
    const dialog = await $('[role="dialog"]');
    await browser.waitUntil(
      async () =>
        (await dialog.isDisplayed().catch(() => false)) && (await dialog.getText()).includes(title),
      { timeout: 10000, timeoutMsg: `Expected transaction dialog: ${title}` },
    );
    return dialog;
  }

  async function waitForEditorFocus(): Promise<void> {
    await browser.waitUntil(
      async () =>
        browser.execute(() =>
          Boolean(document.activeElement?.closest('[data-testid="sql-editor-content"]')),
        ),
      { timeout: 5000, timeoutMsg: 'Dialog close did not restore focus to the SQL editor' },
    );
  }

  async function dispatchKey(
    key: string,
    modifiers: { shiftKey?: boolean; metaKey?: boolean } = {},
  ): Promise<void> {
    await browser.execute(
      (pressedKey: string, withShift: boolean, withMeta: boolean) => {
        document.activeElement?.dispatchEvent(
          new KeyboardEvent('keydown', {
            key: pressedKey,
            shiftKey: withShift,
            metaKey: withMeta,
            bubbles: true,
            cancelable: true,
          }),
        );
      },
      key,
      modifiers.shiftKey ?? false,
      modifiers.metaKey ?? false,
    );
  }

  async function activeControlLabel(): Promise<string> {
    return browser.execute(
      () =>
        document.activeElement?.getAttribute('aria-label') ??
        document.activeElement?.textContent?.trim() ??
        '',
    );
  }

  async function captureDialog(name: string): Promise<DialogMetrics> {
    const metrics = await browser.execute(() => {
      const rect = (element: Element | null): number[] | null => {
        if (!element) return null;
        const { x, y, width, height } = element.getBoundingClientRect();
        return [x, y, width, height].map((value) => Math.round(value * 100) / 100);
      };
      const dialog = document.querySelector('[role="dialog"]');
      const titleId = dialog?.getAttribute('aria-labelledby');
      const title = titleId ? document.getElementById(titleId) : null;
      const footer = dialog?.lastElementChild ?? null;
      const buttons = Array.from(dialog?.querySelectorAll('button') ?? []).map((button) => ({
        label: button.getAttribute('aria-label') ?? button.textContent?.trim() ?? '',
        rect: rect(button) ?? [],
      }));
      return {
        viewport: { width: window.innerWidth, height: window.innerHeight },
        dialog: rect(dialog),
        title: rect(title),
        body: rect(dialog?.children.item(1) ?? null),
        footer: rect(footer),
        buttons,
        activeLabel:
          document.activeElement?.getAttribute('aria-label') ??
          document.activeElement?.textContent?.trim() ??
          '',
      };
    });
    if (artifactDirectory) {
      fs.mkdirSync(artifactDirectory, { recursive: true });
      await browser.saveScreenshot(path.join(artifactDirectory, `${name}.png`));
      fs.writeFileSync(
        path.join(artifactDirectory, `${name}.json`),
        `${JSON.stringify(metrics, null, 2)}\n`,
      );
    }
    return metrics;
  }

  function expectDialogFits(metrics: DialogMetrics, buttonLabels: string[]): void {
    expect(metrics.dialog).not.toBeNull();
    expect(metrics.viewport.width).toBeGreaterThan(0);
    expect(metrics.viewport.height).toBeGreaterThan(0);
    const [x, y, width, height] = metrics.dialog ?? [];
    expect(x).toBeGreaterThanOrEqual(0);
    expect(y).toBeGreaterThanOrEqual(0);
    expect(x + width).toBeLessThanOrEqual(metrics.viewport.width + 0.5);
    expect(y + height).toBeLessThanOrEqual(metrics.viewport.height + 0.5);
    expect(metrics.buttons.map((button) => button.label)).toEqual(buttonLabels);
    expect(metrics.buttons[1].rect[0]).toBeLessThan(metrics.buttons[2].rect[0]);
    expect(metrics.buttons[1].rect[1]).toBeCloseTo(metrics.buttons[2].rect[1], 0);
  }

  it('cancels or confirms unclosed work, then skips or rolls back an aborted transaction', async () => {
    const pendingSql = `BEGIN; INSERT INTO ${relation}(id) VALUES (1);`;
    await runSql(pendingSql);
    let dialog = await waitForDialog('Unclosed transaction detected');
    const unclosed = await captureDialog(`react-r29-unclosed-${THEME_MODE}`);
    expectDialogFits(unclosed, ['Close', 'Cancel', 'Continue']);
    await dispatchKey('Tab', { shiftKey: true });
    expect(await activeControlLabel()).toBe('Continue');
    await dispatchKey('Tab');
    expect(await activeControlLabel()).toBe('Close');
    await dispatchKey('Escape');
    await dialog.waitForDisplayed({ reverse: true, timeout: 5000 });
    await waitForEditorFocus();
    expect(rowCount()).toBe('0');
    expect(backendState()).toBe('idle');

    await runSql(pendingSql);
    dialog = await waitForDialog('Unclosed transaction detected');
    await (await dialog.$('button*=Continue')).click();
    await dialog.waitForDisplayed({ reverse: true, timeout: 5000 });
    await browser.waitUntil(async () => backendState() === 'idle in transaction', {
      timeout: 10000,
      timeoutMsg: 'Continue did not run BEGIN and leave the PostgreSQL session in a transaction',
    });
    expect(rowCount()).toBe('0');

    await runSql('SELECT 1 / 0;');
    dialog = await waitForDialog('Transaction aborted');
    const aborted = await captureDialog(`react-r30-aborted-${THEME_MODE}`);
    expectDialogFits(aborted, ['Close', 'Skip', 'Roll back all']);
    expect((await dialog.getText()).toLowerCase()).toContain('division by zero');
    await dispatchKey('Tab', { shiftKey: true });
    expect(await activeControlLabel()).toBe('Roll back all');
    await dispatchKey('Tab');
    expect(await activeControlLabel()).toBe('Close');
    await (await dialog.$('button*=Skip')).click();
    await dialog.waitForDisplayed({ reverse: true, timeout: 5000 });
    await waitForEditorFocus();
    expect(backendState()).toBe('idle in transaction (aborted)');
    expect(rowCount()).toBe('0');

    await runSql('SELECT 1 AS blocked_until_rollback;');
    dialog = await waitForDialog('Transaction aborted');
    await (await dialog.$('button*=Roll back all')).click();
    await dialog.waitForDisplayed({ reverse: true, timeout: 5000 });
    await waitForEditorFocus();
    await browser.waitUntil(async () => backendState() !== 'idle in transaction (aborted)', {
      timeout: 10000,
      timeoutMsg: 'Roll back all left the PostgreSQL session aborted',
    });
    expect(rowCount()).toBe('0');

    await runSql('SELECT 1 AS recovered_after_rollback;');
    const results = await $('[data-testid="query-results-host"]');
    await results.waitForDisplayed({ timeout: 10000 });
    await browser.waitUntil(
      async () => (await results.getText()).includes('recovered_after_rollback'),
      {
        timeout: 10000,
        timeoutMsg: 'Query execution did not recover after rolling back the aborted transaction',
      },
    );
  });
});
