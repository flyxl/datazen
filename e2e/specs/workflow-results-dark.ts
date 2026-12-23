import { expect, browser, $ } from '@wdio/globals';
import { closeExtraWindows, invokeBackend, switchWorkspaceNav } from '../helpers.js';
import { t } from '../i18n.js';

const RESULTS_WORKFLOW_ID = 'e2e-wf-results-dark';
const EMPTY_WORKFLOW_ID = 'e2e-wf-empty-dark';
const FAILURE_WORKFLOW_ID = 'e2e-wf-failure-dark';

const workflowNames = [
  'E2E Dark Result Layout WF',
  'E2E Dark Empty Result WF',
  'E2E Dark Failure Result WF',
];

async function closeWorkflowTab(workflowName: string): Promise<boolean> {
  let closedAny = false;
  for (let attempt = 0; attempt < 4; attempt += 1) {
    const closed = await browser.execute((name: string) => {
      const tab = Array.from(document.querySelectorAll<HTMLButtonElement>('button')).find(
        (button) =>
          button.textContent?.includes(name) &&
          (button.parentElement?.querySelectorAll('button').length ?? 0) === 2,
      );
      const close = tab?.parentElement?.querySelectorAll<HTMLButtonElement>('button').item(1);
      close?.click();
      return close !== null && close !== undefined;
    }, workflowName);
    if (!closed) return closedAny;
    closedAny = true;
    await browser.pause(250);
  }
  const remainsOpen = await browser.execute(
    (name: string) =>
      Array.from(document.querySelectorAll<HTMLButtonElement>('button')).some(
        (button) =>
          button.textContent?.includes(name) &&
          (button.parentElement?.querySelectorAll('button').length ?? 0) === 2,
      ),
    workflowName,
  );
  if (remainsOpen) throw new Error(`Workflow result tab ${workflowName} stayed open`);
  return closedAny;
}

async function openWorkflowList(): Promise<void> {
  await switchWorkspaceNav(
    'workspace-nav-workflow',
    'workflow-workspace',
    'workflow-workspace-open',
  );
  const switched = await browser.execute(() => {
    const tab = Array.from(document.querySelectorAll<HTMLButtonElement>('button')).find(
      (button) => button.textContent?.trim() === 'Workflows',
    );
    tab?.click();
    return tab !== undefined;
  });
  expect(switched).toBe(true);
}

async function executeWorkflow(workflowName: string, success: boolean): Promise<void> {
  await openWorkflowList();
  const item = await $(`div*=${workflowName}`);
  await item.waitForDisplayed({ timeout: 10000 });
  await item.click();
  const execute = await $('[data-testid="workflow-execute-button"]');
  await execute.waitForClickable({ timeout: 10000 });
  await execute.click();
  await browser.waitUntil(
    async () =>
      (await $('[data-testid="workflow-run-status"]').getAttribute('data-success')) ===
      String(success),
    { timeout: 30000, timeoutMsg: `Workflow ${workflowName} did not finish` },
  );
}

describe('Workflow result layouts Dark (React/Tauri, isolated worker PostgreSQL)', () => {
  let mainWindow = '';

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    const connections = await invokeBackend<{ id: string; name?: string }[]>('get_connections');
    const connection = connections.find(
      (candidate) => candidate.id === 'conn_e2e_pg' || candidate.name === '本地 PostgreSQL',
    );
    const connectionId = connection?.id ?? connections[0]?.id;

    await invokeBackend('workflow_save', {
      workflow: {
        id: RESULTS_WORKFLOW_ID,
        name: workflowNames[0],
        description: 'Dark workflow result layout and dependency fixture',
        variables: [],
        steps: [
          {
            type: 'query',
            id: 's1',
            sql: "SELECT 'person-' || n AS person FROM generate_series(1, 40) AS n",
            connection: connectionId,
          },
          {
            type: 'query',
            id: 's2',
            sql: "SELECT 95 AS chosen, '{{steps.s1.rows.0.person}}' AS person",
            connection: connectionId,
          },
        ],
      },
    });
    await invokeBackend('workflow_save', {
      workflow: {
        id: EMPTY_WORKFLOW_ID,
        name: workflowNames[1],
        description: 'A successful empty PostgreSQL result',
        variables: [],
        steps: [
          {
            type: 'query',
            id: 'empty',
            sql: 'SELECT 1 AS empty_value WHERE false',
            connection: connectionId,
          },
        ],
      },
    });
    await invokeBackend('workflow_save', {
      workflow: {
        id: FAILURE_WORKFLOW_ID,
        name: workflowNames[2],
        description: 'A real SQL exception must stop following steps',
        variables: [],
        steps: [
          {
            type: 'query',
            id: 'before',
            sql: 'SELECT 41 AS prior_value',
            connection: connectionId,
          },
          {
            type: 'query',
            id: 'failure',
            sql: 'SELECT * FROM e2e_workflow_missing_relation_dark',
            connection: connectionId,
          },
          {
            type: 'query',
            id: 'after',
            sql: 'SELECT 987654 AS unreachable_marker',
            connection: connectionId,
          },
        ],
      },
    });
  });

  afterEach(async () => {
    await closeExtraWindows(mainWindow);
    await browser.switchToWindow(mainWindow);
    for (const workflowName of workflowNames) await closeWorkflowTab(workflowName);
  });

  after(async () => {
    await closeExtraWindows(mainWindow);
    await browser.switchToWindow(mainWindow);
    for (const workflowId of [RESULTS_WORKFLOW_ID, EMPTY_WORKFLOW_ID, FAILURE_WORKFLOW_ID]) {
      await invokeBackend('workflow_delete', { workflowId }).catch(() => undefined);
    }
    await invokeBackend('workflow_history_clear', { workflowId: null }).catch(() => undefined);
  });

  it('shows the dependent chosen=95 result, aligned columns and scrollable output', async function () {
    this.timeout(60000);
    await executeWorkflow(workflowNames[0], true);

    const secondStep = await $('button*=s2');
    await secondStep.click();
    await browser.waitUntil(
      async () =>
        browser.execute(() => Boolean(document.querySelector('[data-col-header="chosen"]'))),
      { timeout: 10000, timeoutMsg: 'The dependent s2 result table did not mount' },
    );
    let body = await $('body').getText();
    expect(body).toContain('chosen');
    expect(body).toContain('person-1');
    expect(body).toContain('95');

    const chosenColumn = await browser.execute(() => {
      const header = document.querySelector<HTMLElement>('[data-col-header="chosen"]');
      const cell = document.querySelector<HTMLElement>('[data-dt-col="chosen"]');
      if (!header || !cell) return null;
      return {
        headerLeft: header.getBoundingClientRect().left,
        valueLeft: cell.getBoundingClientRect().left,
        width: header.getBoundingClientRect().width,
      };
    });
    expect(chosenColumn).not.toBeNull();
    expect(
      Math.abs((chosenColumn?.headerLeft ?? 0) - (chosenColumn?.valueLeft ?? 0)),
    ).toBeLessThanOrEqual(1);
    expect(chosenColumn?.width ?? 0).toBeGreaterThanOrEqual(80);
    expect(chosenColumn?.width ?? 0).toBeLessThanOrEqual(110);
    console.log(`[WF Dark] s2 chosen geometry: ${JSON.stringify(chosenColumn)}`);

    await (await $('button*=s1')).click();
    const scroll = await browser.execute(() => {
      const cell = document.querySelector<HTMLElement>('[data-testid="data-table-cell"]');
      let current = cell?.parentElement ?? null;
      let target: HTMLElement | null = null;
      while (current) {
        const style = getComputedStyle(current);
        if (
          ['auto', 'scroll'].includes(style.overflowY) &&
          current.scrollHeight > current.clientHeight + 1
        ) {
          target = current;
          break;
        }
        current = current.parentElement;
      }
      if (!target) return null;
      target.scrollTop = target.scrollHeight;
      target.dispatchEvent(new Event('scroll', { bubbles: true }));
      const personHeader = document.querySelector<HTMLElement>('[data-col-header="person"]');
      return {
        viewport: { width: window.innerWidth, height: window.innerHeight },
        scrollHeight: target.scrollHeight,
        clientHeight: target.clientHeight,
        scrollTop: target.scrollTop,
        personColumnWidth: personHeader?.getBoundingClientRect().width ?? null,
      };
    });
    expect(scroll).not.toBeNull();
    expect(scroll?.scrollHeight).toBeGreaterThan(scroll?.clientHeight ?? 0);
    expect(scroll?.scrollTop).toBeGreaterThan(0);
    expect(Math.abs((scroll?.personColumnWidth ?? 0) - 150)).toBeLessThanOrEqual(10);
    console.log(`[WF Dark] s1 scroll geometry: ${JSON.stringify(scroll)}`);
    await browser.waitUntil(async () => (await $('body').getText()).includes('person-40'), {
      timeout: 10000,
      timeoutMsg: 'The final workflow result row was not rendered after scrolling',
    });
    body = await $('body').getText();
    expect(body).toContain('person-40');

    expect(await closeWorkflowTab(workflowNames[0])).toBe(true);
    await browser.waitUntil(
      async () => (await $('body').getText()).includes(t('workflows.emptyHint')),
      { timeout: 5000, timeoutMsg: 'Closing the result tab did not return to the empty state' },
    );
  });

  it('renders a real empty query result without a data grid', async function () {
    this.timeout(45000);
    await executeWorkflow(workflowNames[1], true);
    const body = await $('body').getText();
    expect(body).toContain('SELECT 1 AS empty_value WHERE false');
    expect(body).toContain(t('workflows.noQueryResult'));
    expect(await $('[data-testid="data-table-cell"]').isExisting()).toBe(false);
  });

  it('shows a real SQL failure, retains the prior result and stops before the next step', async function () {
    this.timeout(45000);
    await executeWorkflow(workflowNames[2], false);
    let body = await $('body').getText();
    expect(body).toContain('failure[query]');
    expect(body.toLowerCase()).toContain('state=failed');
    expect(body).not.toContain('unreachable_marker');

    await (await $('button*=before')).click();
    await browser.waitUntil(async () => (await $('body').getText()).includes('41'), {
      timeout: 5000,
      timeoutMsg: 'The successful step before the error was not retained',
    });
    body = await $('body').getText();
    expect(body).toContain('41');
  });
});
