import { randomUUID } from 'node:crypto';
import { expect, browser, $, $$ } from '@wdio/globals';
import {
  clickCardConnectButton,
  closeExtraWindows,
  emitCrossWindowEvent,
  expandConnectedConnectionInNavigator,
  invokeBackend,
  openConnectionsWorkspace,
  openQueryTab,
  setEditorContent,
  waitForConnectionToolbar,
} from '../helpers.js';

type HostSettings = Record<string, unknown> & {
  sqlExecutionStrategy?: string;
  theme?: Record<string, unknown>;
};

type QueryHistoryEntry = {
  sql: string;
  success: boolean;
  errorMessage?: string | null;
};

type QueryHistoryPage = {
  entries: QueryHistoryEntry[];
};

type AskDialogMetrics = {
  viewport: { width: number; height: number };
  rect: { x: number; y: number; width: number; height: number };
  text: string;
  options: string[];
  buttonLabels: string[];
  previewCount: number;
  background: string;
};

const runMarker = `r28_${randomUUID().replaceAll('-', '').slice(0, 10)}`;
const DIALOG_MARKER = 'data-e2e-query-execution-ask';

async function invokeHistory(search: string): Promise<QueryHistoryEntry[]> {
  const page = await invokeBackend<QueryHistoryPage>('get_query_history_page', {
    limit: 200,
    search,
    order: 'recent',
  });
  return page.entries ?? [];
}

async function waitForHistory(marker: string): Promise<QueryHistoryEntry> {
  let match: QueryHistoryEntry | undefined;
  await browser.waitUntil(
    async () => {
      match = (await invokeHistory(marker)).find((entry) => entry.sql.includes(marker));
      return match !== undefined;
    },
    { timeout: 20000, interval: 250, timeoutMsg: `Query history did not record ${marker}` },
  );
  if (!match) throw new Error(`Expected a history record for ${marker}`);
  return match;
}

async function locateAskDialog(): Promise<boolean> {
  return browser.execute((marker: string) => {
    document.querySelector(`[${marker}]`)?.removeAttribute(marker);
    const dialog = Array.from(document.querySelectorAll<HTMLElement>('[role="dialog"]')).find(
      (element) => element.querySelectorAll('pre').length >= 2,
    );
    if (!dialog) return false;
    dialog.setAttribute(marker, 'true');
    return true;
  }, DIALOG_MARKER);
}

async function readAskDialogMetrics(): Promise<AskDialogMetrics> {
  return browser.execute((marker: string) => {
    const dialog = document.querySelector<HTMLElement>(`[${marker}]`);
    if (!dialog) throw new Error('Ask dialog marker missing');
    const rect = dialog.getBoundingClientRect();
    const buttons = Array.from(dialog.querySelectorAll('button')).map((button) =>
      (button.getAttribute('aria-label') || button.textContent || '').replace(/\s+/g, ' ').trim(),
    );
    const options = Array.from(dialog.querySelectorAll<HTMLElement>('[role="button"]')).map(
      (option) => (option.textContent || '').replace(/\s+/g, ' ').trim(),
    );
    return {
      viewport: { width: window.innerWidth, height: window.innerHeight },
      rect: { x: rect.x, y: rect.y, width: rect.width, height: rect.height },
      text: (dialog.textContent || '').replace(/\s+/g, ' ').trim(),
      options,
      buttonLabels: buttons,
      previewCount: dialog.querySelectorAll('pre').length,
      background: getComputedStyle(dialog).backgroundColor,
    };
  }, DIALOG_MARKER);
}

async function clickExecute(): Promise<void> {
  const execute = await $('[data-testid="editor-execute-button"]');
  await execute.waitForClickable({ timeout: 10000 });
  await execute.click();
}

async function askForCurrentScript(sql: string): Promise<void> {
  await setEditorContent(sql);
  await clickExecute();
  await browser.waitUntil(() => locateAskDialog(), {
    timeout: 10000,
    timeoutMsg: 'Ask execution scope dialog did not open for a multi-statement script',
  });
}

async function closeAskWithEscape(): Promise<void> {
  await browser.keys('Escape');
  await browser.waitUntil(async () => !(await locateAskDialog()), {
    timeout: 5000,
    timeoutMsg: 'Escape did not close the Ask dialog',
  });
}

async function assertFocusReturnedToRun(): Promise<void> {
  await browser.waitUntil(
    async () =>
      browser.execute(
        () => document.activeElement?.getAttribute('data-testid') === 'editor-execute-button',
      ),
    { timeout: 3000, timeoutMsg: 'Focus did not return to the Run button' },
  );
}

describe('R28 Ask execution scope Dark (React/Tauri, isolated PostgreSQL)', () => {
  let mainWindow = '';
  let originalSettings: HostSettings | undefined;

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    originalSettings = await invokeBackend<HostSettings>('get_host_settings');
    await invokeBackend('save_host_settings', {
      settings: { ...originalSettings, sqlExecutionStrategy: 'ask' },
    });
    await browser.refresh();
    await $('[data-testid="workspace-nav-databases"]').waitForDisplayed({ timeout: 15000 });
    await openConnectionsWorkspace();
    await clickCardConnectButton();
    await waitForConnectionToolbar();
    await expandConnectedConnectionInNavigator();
    await openQueryTab();
  });

  after(async () => {
    try {
      await closeExtraWindows(mainWindow);
      if (originalSettings) {
        const current = await invokeBackend<HostSettings>('get_host_settings');
        const restored = {
          ...current,
          sqlExecutionStrategy: originalSettings.sqlExecutionStrategy ?? 'current_statement',
        };
        await invokeBackend('save_host_settings', { settings: restored });
        await emitCrossWindowEvent('datazen:settings-changed', restored);
      }
    } catch {
      // The E2E runner owns the isolated profile and tears down the app process.
    }
  });

  it('keeps the Dark Ask layout within the viewport and cancels without executing', async () => {
    const marker = `${runMarker}_cancel_escape`;
    await askForCurrentScript(`SELECT 8101 AS ${marker}_first;\nSELECT 8102 AS ${marker}_current;`);

    const metrics = await readAskDialogMetrics();
    console.log(`[R28] Ask dialog geometry: ${JSON.stringify(metrics)}`);
    expect(metrics.previewCount).toBe(2);
    expect(metrics.options).toHaveLength(2);
    expect(metrics.options[0]).toContain(`${marker}_current`);
    expect(metrics.options[1]).toContain(`${marker}_first`);
    expect(metrics.buttonLabels.length).toBeGreaterThanOrEqual(2);
    expect(metrics.rect.x).toBeGreaterThanOrEqual(0);
    expect(metrics.rect.y).toBeGreaterThanOrEqual(0);
    expect(metrics.rect.x + metrics.rect.width).toBeLessThanOrEqual(metrics.viewport.width + 1);
    expect(metrics.rect.y + metrics.rect.height).toBeLessThanOrEqual(metrics.viewport.height + 1);
    expect(
      Math.abs(metrics.rect.x + metrics.rect.width / 2 - metrics.viewport.width / 2),
    ).toBeLessThanOrEqual(2);
    expect(
      Math.abs(metrics.rect.y + metrics.rect.height / 2 - metrics.viewport.height / 2),
    ).toBeLessThanOrEqual(2);
    expect(metrics.background).not.toBe('rgba(0, 0, 0, 0)');

    await closeAskWithEscape();
    await assertFocusReturnedToRun();
    expect(await invokeHistory(marker)).toHaveLength(0);
  });

  it('Cancel dismisses Ask without recording an execution and restores focus', async () => {
    const marker = `${runMarker}_cancel_button`;
    await askForCurrentScript(`SELECT 8201 AS ${marker}_first; SELECT 8202 AS ${marker}_current;`);
    const metrics = await readAskDialogMetrics();
    const cancel = await browser.execute((dialogMarker: string) => {
      const dialog = document.querySelector<HTMLElement>(`[${dialogMarker}]`);
      const buttons = Array.from(dialog?.querySelectorAll<HTMLButtonElement>('button') ?? []);
      buttons[buttons.length - 1]?.click();
      dialog?.removeAttribute(dialogMarker);
      return buttons.length;
    }, DIALOG_MARKER);
    expect(cancel).toBeGreaterThanOrEqual(2);
    await browser.waitUntil(async () => !(await locateAskDialog()), { timeout: 5000 });
    await assertFocusReturnedToRun();
    expect(await invokeHistory(marker)).toHaveLength(0);
    expect(metrics.options).toHaveLength(2);
  });

  it('Run current executes only the statement under the cursor', async () => {
    const marker = `${runMarker}_current`;
    await askForCurrentScript(`SELECT 8301 AS ${marker}_first;\nSELECT 8302 AS ${marker}_current;`);
    await browser.execute((dialogMarker: string) => {
      const dialog = document.querySelector<HTMLElement>(`[${dialogMarker}]`);
      dialog?.querySelector<HTMLElement>('[role="button"]')?.click();
      dialog?.removeAttribute(dialogMarker);
    }, DIALOG_MARKER);
    const entry = await waitForHistory(marker);
    expect(entry.success).toBe(true);
    expect(entry.sql).toContain(`${marker}_current`);
    expect(entry.sql).not.toContain(`${marker}_first`);
  });

  it('Run entire submits both statements and reports a real PostgreSQL error', async () => {
    const marker = `${runMarker}_entire_error`;
    const missing = `${marker}_missing_relation`;
    await askForCurrentScript(`SELECT 8401 AS ${marker}_first;\nSELECT * FROM ${missing};`);
    await browser.execute((dialogMarker: string) => {
      const dialog = document.querySelector<HTMLElement>(`[${dialogMarker}]`);
      const options = Array.from(dialog?.querySelectorAll<HTMLElement>('[role="button"]') ?? []);
      options[options.length - 1]?.click();
      dialog?.removeAttribute(dialogMarker);
    }, DIALOG_MARKER);
    const entry = await waitForHistory(marker);
    expect(entry.success).toBe(false);
    expect(entry.sql).toContain(`${marker}_first`);
    expect(entry.sql).toContain(missing);
    expect(entry.errorMessage).toBeTruthy();
    const errorPanel = await $('[data-testid="query-error-message"]');
    await errorPanel.waitForDisplayed({ timeout: 10000 });
    expect((await errorPanel.getText()).trim().length).toBeGreaterThan(0);
  });

  it('a single statement bypasses Ask and executes normally', async () => {
    const marker = `${runMarker}_single`;
    await setEditorContent(`SELECT 8501 AS ${marker};`);
    await clickExecute();
    await browser.waitUntil(async () => !(await locateAskDialog()), {
      timeout: 3000,
      timeoutMsg: 'Single-statement SQL should bypass the Ask dialog',
    });
    const entry = await waitForHistory(marker);
    expect(entry.success).toBe(true);
    expect(entry.sql).toContain(marker);
  });
});
