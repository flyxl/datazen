import { randomUUID } from 'node:crypto';
import { mkdirSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { expect, browser, $ } from '@wdio/globals';
import {
  backFromSettingsInMainWindow,
  connectSeededPgInWorkspace,
  executeSQLChecked,
  invokeBackend,
  openQueryTab,
  openSettingsInMainWindow,
} from '../helpers.js';
import { t } from '../i18n.js';

interface QueryHistoryRow {
  id: string;
  sql: string;
  success: boolean;
}

interface QueryHistoryPage {
  entries: QueryHistoryRow[];
  total: number;
}

interface WorkflowHistoryRow {
  id: string;
  workflowId: string;
  success: boolean;
}

interface WorkflowExecutionResult {
  success: boolean;
  error: string | null;
}

interface DialogGeometry {
  viewport: { width: number; height: number };
  x: number;
  y: number;
  width: number;
  height: number;
  background: string;
}

const RUN_ID = randomUUID().replaceAll('-', '').slice(0, 12);
const QUERY_MARKER = `r72_cleanup_query_${RUN_ID}`;
const WORKFLOW_ID = `r72-cleanup-${RUN_ID}`;
const evidenceDirectory = path.join(tmpdir(), `datazen-r72-dark-${RUN_ID}`);
mkdirSync(evidenceDirectory, { recursive: true });

async function queryRows(): Promise<QueryHistoryRow[]> {
  const page = await invokeBackend<QueryHistoryPage>('get_query_history_page', {
    limit: 100,
    connectionId: null,
    database: null,
    schema: null,
    search: QUERY_MARKER,
    since: null,
    until: null,
    order: 'recent',
  });
  return page.entries;
}

async function workflowRows(): Promise<WorkflowHistoryRow[]> {
  return invokeBackend<WorkflowHistoryRow[]>('workflow_history_list', {
    workflowId: WORKFLOW_ID,
  });
}

async function seedQuery(suffix: string): Promise<void> {
  await backFromSettingsInMainWindow().catch(() => undefined);
  await connectSeededPgInWorkspace();
  await openQueryTab();
  await executeSQLChecked(`SELECT '${QUERY_MARKER}_${suffix}' AS marker`);
  await browser.waitUntil(async () => (await queryRows()).some((row) => row.sql.includes(suffix)), {
    timeout: 15000,
    timeoutMsg: `Query history did not persist ${suffix}`,
  });
}

async function seedWorkflow(): Promise<void> {
  await invokeBackend('workflow_save', {
    workflow: {
      id: WORKFLOW_ID,
      name: `R72 cleanup ${RUN_ID}`,
      description: 'Isolated history cleanup acceptance fixture',
      variables: [],
      steps: [
        {
          type: 'query',
          id: 'marker',
          sql: `SELECT '${WORKFLOW_ID}' AS marker`,
          connection: 'conn_e2e_pg',
        },
      ],
    },
  });
  const result = await invokeBackend<WorkflowExecutionResult>('workflow_execute', {
    workflowId: WORKFLOW_ID,
    variables: {},
    connectionId: 'conn_e2e_pg',
  });
  expect(result.success).toBe(true);
  await browser.waitUntil(async () => (await workflowRows()).length > 0, {
    timeout: 15000,
    timeoutMsg: 'Workflow execution history did not persist',
  });
}

async function setScope(testId: string, checked: boolean): Promise<void> {
  const control = await $(`[data-testid="${testId}"]`);
  if ((await control.isSelected()) !== checked) await control.click();
  expect(await control.isSelected()).toBe(checked);
}

async function setViewport(width: number, height: number): Promise<void> {
  await browser.setWindowSize(width, height);
  await browser.waitUntil(
    () =>
      browser.execute(
        (size: { width: number; height: number }) =>
          window.innerWidth === size.width && window.innerHeight === size.height,
        { width, height },
      ),
    { timeout: 5000, timeoutMsg: `WebView did not settle at ${width}x${height}` },
  );
}

async function openClearAllReview(): Promise<DialogGeometry> {
  await $('[data-testid="data-cleanup-clear-all"]').click();
  await browser.execute(() => {
    document.querySelector<HTMLElement>('[data-testid="data-cleanup-run"]')?.focus();
  });
  await $('[data-testid="data-cleanup-run"]').click();
  await $('[data-testid="confirm-dialog-ok"]').waitForDisplayed({ timeout: 8000 });
  const geometry = await browser.execute(() => {
    const dialog = document.querySelector<HTMLElement>('[role="dialog"]');
    if (!dialog) throw new Error('History cleanup confirmation is missing');
    const rect = dialog.getBoundingClientRect();
    return {
      viewport: { width: window.innerWidth, height: window.innerHeight },
      x: rect.x,
      y: rect.y,
      width: rect.width,
      height: rect.height,
      background: getComputedStyle(dialog).backgroundColor,
    };
  });
  expect(geometry.background).not.toBe('rgba(0, 0, 0, 0)');
  expect(geometry.x).toBeGreaterThanOrEqual(12);
  expect(geometry.y).toBeGreaterThanOrEqual(12);
  expect(geometry.x + geometry.width).toBeLessThanOrEqual(geometry.viewport.width - 12);
  expect(geometry.y + geometry.height).toBeLessThanOrEqual(geometry.viewport.height - 12);
  return geometry;
}

async function assertFocusReturned(): Promise<void> {
  try {
    await browser.waitUntil(
      () =>
        browser.execute(
          () => document.activeElement?.getAttribute('data-testid') === 'data-cleanup-run',
        ),
      { timeout: 3000, timeoutMsg: 'Closing cleanup confirmation did not restore focus to Run' },
    );
  } catch (error) {
    const active = await browser.execute(() => {
      const element = document.activeElement as HTMLElement | null;
      return element
        ? {
            tag: element.tagName,
            testId: element.dataset.testid ?? null,
            role: element.getAttribute('role'),
            label: element.getAttribute('aria-label'),
            text: element.textContent?.trim().slice(0, 120) ?? '',
          }
        : null;
    });
    throw new Error(`Cleanup focus mismatch: ${JSON.stringify(active)}; ${String(error)}`);
  }
}

async function acceptReview(): Promise<void> {
  await $('[data-testid="confirm-dialog-ok"]').click();
  await $('[data-testid="confirm-dialog-ok"]').waitForDisplayed({ reverse: true, timeout: 8000 });
  await assertFocusReturned();
  await $('[data-testid="data-cleanup-section"]').waitForDisplayed({ timeout: 8000 });
}

describe('R72 data cleanup Dark (React/Tauri, isolated worker PostgreSQL)', () => {
  let mainWindow = '';

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    await connectSeededPgInWorkspace();
    await openQueryTab();
    await executeSQLChecked(`SELECT '${QUERY_MARKER}_initial' AS marker`);
    await browser.waitUntil(async () => (await queryRows()).length === 1, {
      timeout: 15000,
      timeoutMsg: 'Initial query history fixture did not persist',
    });
    await seedWorkflow();
    await openSettingsInMainWindow('behavior');
    const dark = await browser.execute(
      () =>
        document.documentElement.classList.contains('dark') ||
        document.body.classList.contains('dark'),
    );
    expect(dark).toBe(true);
  });

  after(async () => {
    await backFromSettingsInMainWindow().catch(() => undefined);
    const rows = await queryRows().catch(() => []);
    for (const row of rows)
      await invokeBackend('delete_query_history', { id: row.id }).catch(() => undefined);
    await invokeBackend('workflow_history_clear', { workflowId: WORKFLOW_ID }).catch(
      () => undefined,
    );
    await invokeBackend('workflow_delete', { workflowId: WORKFLOW_ID }).catch(() => undefined);
    if (mainWindow) await browser.switchToWindow(mainWindow).catch(() => undefined);
  });

  it('clears query-only, workflow-only and combined scopes with cancellation, Escape, layout and focus checks', async function () {
    this.timeout(120000);

    const initialWorkflows = await workflowRows();
    expect(initialWorkflows.length).toBe(1);
    expect((await queryRows()).length).toBe(1);
    await setScope('data-cleanup-scope-query', false);
    await setScope('data-cleanup-scope-workflow', false);
    await $('[data-testid="data-cleanup-run"]').click();
    await $('[data-testid="data-cleanup-section"]').waitForDisplayed({ timeout: 5000 });
    expect(await $('[data-testid="data-cleanup-section"]').getText()).toContain(
      t('settings.dataCleanup.noScope'),
    );
    expect((await queryRows()).length).toBe(1);
    expect((await workflowRows()).length).toBe(1);

    await setScope('data-cleanup-scope-query', true);
    await setScope('data-cleanup-scope-workflow', false);
    await setViewport(1440, 900);
    const queryGeometry = await openClearAllReview();
    expect(queryGeometry.width).toBeLessThan(600);
    await browser.saveScreenshot(path.join(evidenceDirectory, 'react-query-review-1440x900.png'));
    expect((await queryRows()).length).toBe(1);
    expect((await workflowRows()).length).toBe(1);
    await $('[data-testid="confirm-dialog-cancel"]').click();
    await $('[data-testid="confirm-dialog-ok"]').waitForDisplayed({ reverse: true, timeout: 8000 });
    await assertFocusReturned();
    expect((await queryRows()).length).toBe(1);
    expect((await workflowRows()).length).toBe(1);

    await openClearAllReview();
    await acceptReview();
    await browser.waitUntil(async () => (await queryRows()).length === 0, {
      timeout: 15000,
      timeoutMsg: 'Confirmed query-only cleanup retained query history',
    });
    expect((await workflowRows()).length).toBe(1);

    await seedQuery('workflow-only-guard');
    await openSettingsInMainWindow('behavior');
    await setViewport(960, 640);
    await setScope('data-cleanup-scope-query', false);
    await setScope('data-cleanup-scope-workflow', true);
    const workflowGeometry = await openClearAllReview();
    expect(workflowGeometry.width).toBeLessThan(600);
    await browser.saveScreenshot(path.join(evidenceDirectory, 'react-workflow-review-960x640.png'));
    const queryBeforeWorkflowOnly = await queryRows();
    expect(queryBeforeWorkflowOnly.length).toBe(1);
    expect((await workflowRows()).length).toBe(1);
    await browser.keys('Escape');
    await $('[data-testid="confirm-dialog-ok"]').waitForDisplayed({ reverse: true, timeout: 8000 });
    await assertFocusReturned();
    expect((await queryRows()).length).toBe(1);
    expect((await workflowRows()).length).toBe(1);

    await openClearAllReview();
    await acceptReview();
    await browser.waitUntil(async () => (await workflowRows()).length === 0, {
      timeout: 15000,
      timeoutMsg: 'Confirmed workflow-only cleanup retained workflow history',
    });
    expect((await queryRows()).length).toBe(1);

    await seedWorkflow();
    await openSettingsInMainWindow('behavior');
    await setScope('data-cleanup-scope-query', true);
    await setScope('data-cleanup-scope-workflow', true);
    await openClearAllReview();
    await browser.saveScreenshot(path.join(evidenceDirectory, 'react-combined-review-960x640.png'));
    expect((await queryRows()).length).toBe(1);
    expect((await workflowRows()).length).toBe(1);
    await acceptReview();
    await browser.waitUntil(
      async () => (await queryRows()).length === 0 && (await workflowRows()).length === 0,
      {
        timeout: 15000,
        timeoutMsg: 'Confirmed combined cleanup retained query or workflow history',
      },
    );
  });
});
