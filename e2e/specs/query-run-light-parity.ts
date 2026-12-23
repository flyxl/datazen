import fs from 'node:fs';
import path from 'node:path';
import { expect, browser, $ } from '@wdio/globals';
import {
  clickCardConnectButton,
  closeExtraWindows,
  expandConnectedConnectionInNavigator,
  invokeBackend,
  openConnectionsWorkspace,
  openQueryTab,
  setEditorContent,
  waitForConnectionToolbar,
} from '../helpers.js';

const THEME_MODE = process.env.E2E_THEME_MODE === 'dark' ? 'dark' : 'light';
const connectionId = `query_run_${THEME_MODE}_${Date.now().toString(36)}`;
const connectionName = `Query Run ${THEME_MODE} ${Date.now().toString(36)}`;
const artifactDirectory = process.env.DATAZEN_QUERY_RUN_PARITY_DIR;

type RunStateMetrics = {
  viewport: { width: number; height: number };
  geometry: Record<string, number[] | null>;
  errorMessage: string;
  cancelButtonDisabled: boolean | null;
};

describe(`Query run ${THEME_MODE} headless parity states`, () => {
  let mainWindow: string;
  let originalSettings: Record<string, unknown> | undefined;

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    originalSettings = await invokeBackend<Record<string, unknown>>('get_host_settings');
    const theme =
      typeof originalSettings.theme === 'object' && originalSettings.theme !== null
        ? (originalSettings.theme as Record<string, unknown>)
        : {};
    await invokeBackend('save_host_settings', {
      settings: {
        ...originalSettings,
        language: 'en',
        theme: { ...theme, mode: THEME_MODE, packId: null },
      },
    });
    await invokeBackend('save_connection', {
      config: {
        id: connectionId,
        name: connectionName,
        databaseType: 'postgresql',
        host: process.env.E2E_PG_HOST || '127.0.0.1',
        port: Number(process.env.E2E_PG_PORT) || 5432,
        username: process.env.E2E_PG_USER || 'postgres',
        password: process.env.E2E_PG_PASSWORD || '',
        database: process.env.E2E_PG_DB || 'datazen_e2e',
        group: 'E2E',
        sslMode: 'disable',
        readOnly: false,
      },
    });
    await browser.execute(() => location.reload());
    await openConnectionsWorkspace();
    expect(await clickCardConnectButton(connectionName)).toBe(true);
    await waitForConnectionToolbar();
    await expandConnectedConnectionInNavigator(connectionName);
    await openQueryTab();
  });

  after(async () => {
    await closeExtraWindows(mainWindow).catch(() => {});
    await invokeBackend('delete_connection', { id: connectionId }).catch(() => undefined);
    if (originalSettings) {
      await invokeBackend('save_host_settings', { settings: originalSettings }).catch(
        () => undefined,
      );
    }
    await browser.execute(() => location.reload()).catch(() => undefined);
  });

  async function captureState(name: string): Promise<RunStateMetrics> {
    const metrics = await browser.execute(() => {
      const rectFor = (element: Element | null): number[] | null => {
        if (!element) return null;
        const { x, y, width, height } = element.getBoundingClientRect();
        return [x, y, width, height].map((value) => Math.round(value * 100) / 100);
      };
      const rect = (selector: string): number[] | null => rectFor(document.querySelector(selector));
      const cancelButton = document.querySelector('[data-testid="editor-stop-button"]');
      return {
        viewport: { width: window.innerWidth, height: window.innerHeight },
        errorMessage:
          document.querySelector('[data-testid="query-error-message"]')?.textContent?.trim() ?? '',
        cancelButtonDisabled:
          cancelButton instanceof HTMLButtonElement ? cancelButton.disabled : null,
        geometry: {
          queryPanel: rect('[data-testid="query-panel"]'),
          editor: rect('[data-testid="query-editor-host"]'),
          executionStatus: rect('[data-testid="query-execution-status"]'),
          stopButton: rect('[data-testid="editor-stop-button"]'),
          results: rect('[data-testid="query-results-host"]'),
          error: rect('[data-testid="query-error-message"]'),
          errorPanel: rectFor(
            document.querySelector('[data-testid="query-error-message"]')?.parentElement ?? null,
          ),
          errorActions: rectFor(
            document.querySelector('[data-testid="query-explain-error"]')?.parentElement ?? null,
          ),
          errorCopy: rect('[data-testid="query-copy-error"]'),
          errorExplain: rect('[data-testid="query-explain-error"]'),
          errorFixSql: rect('[data-testid="query-fix-sql"]'),
          errorRetry: rect('[data-testid="query-retry"]'),
          errorAskInChat: rect('[data-testid="query-ask-in-chat"]'),
          transactionDialog: rect('[role="dialog"]'),
        },
      };
    });
    if (artifactDirectory) {
      fs.mkdirSync(artifactDirectory, { recursive: true });
      await browser.saveScreenshot(
        path.join(artifactDirectory, `react-query-${name}-${THEME_MODE}-960x720.png`),
      );
      fs.writeFileSync(
        path.join(artifactDirectory, `react-query-${name}-${THEME_MODE}-960x720.json`),
        `${JSON.stringify(metrics, null, 2)}\n`,
      );
    }
    return metrics;
  }

  it('captures running, failed, and unclosed transaction states', async () => {
    await setEditorContent('SELECT pg_sleep(30);');
    await (await $('[data-testid="editor-execute-button"]')).click();
    const stop = await $('[data-testid="editor-stop-button"]');
    await stop.waitForDisplayed({ timeout: 10000 });
    await browser.waitUntil(async () => stop.isEnabled(), {
      timeout: 10000,
      timeoutMsg: 'PostgreSQL cancellation capability did not become available',
    });
    const running = await captureState('running');
    expect(running.viewport).toEqual({ width: 960, height: 720 });
    expect(running.geometry.stopButton).not.toBeNull();
    expect(running.cancelButtonDisabled).toBe(false);
    await browser.execute(() => {
      const button = document.querySelector('[data-testid="editor-stop-button"]');
      if (button instanceof HTMLElement) button.click();
    });
    await browser.waitUntil(async () => !(await stop.isDisplayed().catch(() => false)), {
      timeout: 10000,
      timeoutMsg: 'PostgreSQL query did not stop after the in-page cancellation',
    });

    await setEditorContent('SELECT * FROM public.rune_missing_light_parity;');
    await (await $('[data-testid="editor-execute-button"]')).click();
    const error = await $('[data-testid="query-error-message"]');
    await error.waitForDisplayed({ timeout: 15000 });
    const failed = await captureState('error');
    expect(failed.geometry.error).not.toBeNull();
    expect(failed.errorMessage).toContain('rune_missing_light_parity');
    expect(failed.errorMessage.startsWith('failed: ')).toBe(true);
    expect(failed.errorMessage.endsWith('; effect: unknown')).toBe(true);
    expect(failed.errorMessage).not.toContain('/Users/');
    for (const action of [
      failed.geometry.errorActions,
      failed.geometry.errorCopy,
      failed.geometry.errorExplain,
      failed.geometry.errorFixSql,
      failed.geometry.errorRetry,
      failed.geometry.errorAskInChat,
    ]) {
      expect(action).not.toBeNull();
    }

    await browser.execute(() => location.reload());
    await openConnectionsWorkspace();
    expect(await clickCardConnectButton(connectionName)).toBe(true);
    await waitForConnectionToolbar();
    await expandConnectedConnectionInNavigator(connectionName);
    await openQueryTab();

    await setEditorContent('BEGIN;');
    await (await $('[data-testid="editor-execute-button"]')).click();
    const dialog = await $('[role="dialog"]');
    await dialog.waitForDisplayed({ timeout: 10000 });
    await expect(dialog).toBeDisplayed();
    const transaction = await captureState('transaction');
    expect(transaction.geometry.transactionDialog).not.toBeNull();
    const buttons = await dialog.$$('button');
    let cancelled = false;
    for (const button of buttons) {
      if ((await button.getText()).trim() === 'Cancel') {
        await button.click();
        cancelled = true;
        break;
      }
    }
    expect(cancelled).toBe(true);
    await browser.waitUntil(async () => !(await dialog.isDisplayed().catch(() => false)), {
      timeout: 5000,
      timeoutMsg: 'Unclosed transaction preview did not close after Cancel',
    });
  });
});
