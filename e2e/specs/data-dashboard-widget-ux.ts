import { expect, browser, $, $$ } from '@wdio/globals';
import { closeExtraWindows } from '../helpers.js';
import { t } from '../i18n.js';
import {
  assertDashboardDarkTheme,
  E2E_DASHBOARD_PREFIX,
  cleanupDashboard,
  createEmptyDashboard,
  getSeededConnectionId,
  invokeBackend,
  openDashboardFromMain,
  seedSqlWidget,
} from '../helpers/data-dashboard.js';

const DASHBOARD_ID = `${E2E_DASHBOARD_PREFIX}-ux`;

interface DashboardSqlEditorView {
  state: { doc: { length: number; toString(): string } };
  dispatch(spec: { changes: { from: number; to: number; insert: string } }): void;
}

async function chooseSelectOption(testId: string, index: number) {
  await browser.execute((id: string) => {
    (document.querySelector(`[data-testid="${id}"]`) as HTMLElement | null)?.click();
  }, testId);
  await browser.waitUntil(
    async () => {
      const options = await $$('[data-testid="select-option"]');
      return (await options.length) > index;
    },
    {
      timeout: 5000,
      timeoutMsg: `select ${testId} did not open its options`,
    },
  );
  const selected = await browser.execute((optionIndex: number) => {
    const option = document.querySelector<HTMLElement>(
      `[data-testid="select-option"][data-option-idx="${optionIndex}"]`,
    );
    if (!option) return false;
    option.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true }));
    option.click();
    return true;
  }, index);
  if (!selected) throw new Error(`select ${testId} did not have option ${index}`);
}

async function replaceDashboardSql(value: string) {
  const replaced = await browser.execute((sql: string) => {
    const editor = document.querySelector('[data-testid="dashboard-sql-editor"] .cm-editor') as
      | (HTMLElement & { cmView?: { view: DashboardSqlEditorView } })
      | null;
    const view = editor?.cmView?.view;
    if (!view) return false;
    view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: sql } });
    return view.state.doc.toString() === sql;
  }, value);
  if (!replaced) throw new Error('dashboard CodeMirror did not accept the edited SQL');
}

describe('数据看板组件 UX (UJ-05, UJ-06, UJ-09)', () => {
  let mainWindow: string;

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    await browser.pause(1000);
    const connectionId = await getSeededConnectionId();
    await cleanupDashboard(DASHBOARD_ID);
    await createEmptyDashboard(DASHBOARD_ID, 'E2E UX Board');
    await seedSqlWidget(DASHBOARD_ID, connectionId, {
      title: 'E2E UX Widget',
      sql: "SELECT 'A' AS category, 10 AS amount UNION ALL SELECT 'B', 20",
      xAxis: 'category',
      yAxes: ['amount'],
    });
  });

  after(async () => {
    try {
      await browser.switchToWindow(mainWindow);
      await cleanupDashboard(DASHBOARD_ID);
    } catch {
      /* ok */
    }
    await closeExtraWindows(mainWindow);
  });

  beforeEach(async () => {
    await browser.switchToWindow(mainWindow);
    await openDashboardFromMain(mainWindow);
    await assertDashboardDarkTheme();

    const refreshAll = await $('[data-testid="dashboard-refresh-all"]');
    await refreshAll.waitForDisplayed({ timeout: 5000 });
    await refreshAll.click();
    await browser.waitUntil(
      async () => {
        const tiles = await $$('[data-testid="dashboard-tile"]');
        return (await tiles.length) >= 1;
      },
      {
        timeout: 15000,
        timeoutMsg: '等待 tile 渲染',
      },
    );
    // Wait until a successful run paints chart (or table if already toggled).
    await browser.waitUntil(
      async () => {
        const chart = await $('[data-testid="dashboard-tile-chart"]');
        const table = await $('[data-testid="dashboard-tile-table"]');
        return (await chart.isExisting()) || (await table.isExisting());
      },
      { timeout: 20000, timeoutMsg: '等待组件数据渲染' },
    );
  });

  it('UJ-05: 应能切换图表/表格视图', async () => {
    const tableBtn = await $('[data-testid="widget-view-table"]');
    await tableBtn.waitForDisplayed({ timeout: 5000 });
    await tableBtn.click();

    await browser.waitUntil(
      async () => (await $('[data-testid="dashboard-tile-table"]')).isDisplayed(),
      { timeout: 10000, timeoutMsg: '等待表格视图' },
    );
    // Confirm the table view actually paints grid cells (not just the shell).
    await browser.waitUntil(
      async () =>
        browser.execute(
          () => document.querySelectorAll('[data-testid="data-table-cell"]').length > 0,
        ),
      { timeout: 10000, timeoutMsg: '表格视图像素未渲染' },
    );

    const chartBtn = await $('[data-testid="widget-view-chart"]');
    await chartBtn.click();
    await browser.waitUntil(
      async () => (await $('[data-testid="dashboard-tile-chart"]')).isDisplayed(),
      { timeout: 10000, timeoutMsg: '等待图表视图' },
    );
  });

  it('可全屏展开表格并返回原磁贴', async () => {
    const tableBtn = await $('[data-testid="widget-view-table"]');
    await tableBtn.click();
    await browser.waitUntil(
      async () => (await $('[data-testid="dashboard-tile-table"]')).isDisplayed(),
      { timeout: 10000, timeoutMsg: '等待磁贴表格视图' },
    );

    await $('[data-testid="dashboard-tile-expand"]').click();
    await browser.waitUntil(
      async () =>
        browser.execute(() => Boolean(document.querySelector('div.fixed.inset-0.top-10.z-50'))),
      { timeout: 5000, timeoutMsg: '等待全屏磁贴' },
    );
    const overlayRect = await browser.execute(() => {
      const overlay = document.querySelector<HTMLElement>('div.fixed.inset-0.top-10.z-50');
      if (!overlay) return null;
      const rect = overlay.getBoundingClientRect();
      return { top: rect.top, height: rect.height, viewportHeight: window.innerHeight };
    });
    if (!overlayRect) throw new Error('Expanded dashboard tile is missing');
    expect(overlayRect.top).toBe(40);
    expect(overlayRect.height).toBe(overlayRect.viewportHeight - 40);

    const collapse = await $(`button[title="${t('dashboard.collapse')}"]`);
    await expect(collapse).toBeDisplayed();
    await collapse.click();
    await browser.waitUntil(
      async () => browser.execute(() => !document.querySelector('div.fixed.inset-0.top-10.z-50')),
      { timeout: 5000, timeoutMsg: '全屏磁贴未关闭' },
    );
    await expect(await $('[data-testid="dashboard-tile-table"]')).toBeDisplayed();
  });

  it('UJ-06: 应打开组件编辑抽屉', async () => {
    const editBtns = await $$('[data-testid="dashboard-tile-edit"]');
    expect(editBtns.length).toBeGreaterThanOrEqual(1);
    await editBtns[0].click();

    const drawer = await $('[data-testid="widget-editor-drawer"]');
    await drawer.waitForDisplayed({ timeout: 5000 });
    const text = await drawer.getText();
    expect(
      text.includes('编辑组件') ||
        text.includes('Edit widget') ||
        text.includes('SQL') ||
        text.includes('dashboard.editWidget'),
    ).toBe(true);

    const sqlEditor = await $('[data-testid="dashboard-sql-editor"]');
    if (await sqlEditor.isExisting()) {
      await expect(await $('[data-testid="dashboard-sql-editor"] .cm-editor')).toBeDisplayed();
    }

    await browser.keys('Escape');
    await browser.pause(400);
  });

  it('UJ-09: 应打开运行历史抽屉', async () => {
    const historyBtns = await $$('[data-testid="dashboard-tile-history"]');
    expect(historyBtns.length).toBeGreaterThanOrEqual(1);
    await historyBtns[0].click();

    const drawer = await $('[data-testid="run-history-drawer"]');
    await drawer.waitForDisplayed({ timeout: 5000 });
    await browser.waitUntil(
      async () => {
        const text = await drawer.getText();
        return (
          text.includes('运行历史') ||
          text.includes('Run history') ||
          text.includes('ok') ||
          text.length > 10
        );
      },
      { timeout: 10000, timeoutMsg: '等待历史抽屉内容' },
    );

    await browser.keys('Escape');
    await browser.pause(400);
  });

  it('保存完整组件编辑并运行新的 SQL 结果', async () => {
    await $('[data-testid="dashboard-tile-edit"]').click();
    const drawer = await $('[data-testid="widget-editor-drawer"]');
    await drawer.waitForDisplayed({ timeout: 5000 });

    await $('[data-testid="widget-editor-title-field"]').setValue('Editable report');
    await replaceDashboardSql("SELECT 'Edited' AS category, 77 AS amount");

    await chooseSelectOption('widget-editor-refresh-mode', 1);
    const enabled = await $('[data-testid="widget-editor-enabled"]');
    if (!(await enabled.isSelected())) await enabled.click();
    await chooseSelectOption('widget-editor-view-mode', 0);
    await $('[data-testid="widget-editor-chart-type"]').waitForDisplayed({ timeout: 5000 });
    await chooseSelectOption('widget-editor-chart-type', 1);
    await $('[data-testid="widget-editor-y-axes"]').setValue('amount');
    await chooseSelectOption('widget-editor-view-mode', 1);

    const alertEnabled = await $('[data-testid="widget-editor-alert-enabled"]');
    if (!(await alertEnabled.isSelected())) await alertEnabled.click();
    await $('[data-testid="widget-editor-alert-column"]').setValue('amount');
    await chooseSelectOption('widget-editor-alert-operator', 1);
    await $('[data-testid="widget-editor-alert-threshold"]').setValue('40');
    await $('[data-testid="widget-editor-save"]').click();
    await drawer.waitForDisplayed({ reverse: true, timeout: 10000 });

    const dashboard = await invokeBackend<{
      widgets: Array<{
        id: string;
        workflowId: string;
        title: string;
        viewMode: string;
        chartConfig?: { chartType: string; yAxes: string[] };
        refresh: { mode: string };
        enabled: boolean;
        alert?: { metric: { column: string }; op: string; threshold: number };
      }>;
    }>('get_dashboard', { id: DASHBOARD_ID });
    const [widget] = dashboard.widgets;
    const recipe = await invokeBackend<{
      steps: Array<{ type: string; sql?: string }>;
    }>('workflow_get', { workflowId: widget!.workflowId });
    expect(recipe.steps[0]?.sql).toBe("SELECT 'Edited' AS category, 77 AS amount");
    expect(widget).toMatchObject({
      title: 'Editable report',
      viewMode: 'table',
      refresh: { mode: 'onOpen' },
      enabled: true,
      chartConfig: { chartType: 'line', yAxes: ['amount'] },
      alert: { metric: { column: 'amount' }, op: '>=', threshold: 40 },
    });

    const table = await $('[data-testid="dashboard-tile-table"]');
    await table.waitForDisplayed({ timeout: 20000 });
    await browser.waitUntil(async () => (await table.getText()).includes('77'), {
      timeout: 20000,
      timeoutMsg: 'the edited SQL result did not replace the previous widget data',
    });
    expect(await table.getText()).toContain('Edited');
  });

  it('Dark 窄窗全屏可 Escape 关闭并回焦，SQL 终态错误替换图表', async () => {
    const originalSize = await browser.getWindowSize();
    try {
      await browser.setWindowSize(960, 640);
      expect(await browser.execute(() => document.documentElement.classList.contains('dark'))).toBe(
        true,
      );
      await $('[data-testid="widget-view-chart"]').click();
      await browser.waitUntil(
        async () => await $('[data-testid="dashboard-tile-chart"]').isExisting(),
        {
          timeout: 10000,
          timeoutMsg: 'the successful dashboard chart did not render before expansion',
        },
      );

      const expand = await $('[data-testid="dashboard-tile-expand"]');
      await expand.click();
      const dialog = await $('[data-testid="dashboard-tile-fullscreen"]');
      await dialog.waitForDisplayed({ timeout: 5000 });
      const geometry = await browser.execute(() => {
        const overlay = document.querySelector<HTMLElement>(
          '[data-testid="dashboard-tile-fullscreen"]',
        );
        if (!overlay) return null;
        const rect = overlay.getBoundingClientRect();
        return {
          top: rect.top,
          height: rect.height,
          viewportHeight: window.innerHeight,
          title: overlay.getAttribute('aria-label'),
          dark: document.documentElement.classList.contains('dark'),
          focused: (document.activeElement as HTMLElement | null)?.dataset.testid,
        };
      });
      if (!geometry) throw new Error('Dashboard fullscreen geometry is missing');
      expect(geometry.top).toBe(40);
      expect(geometry.height).toBe(geometry.viewportHeight - 40);
      expect(geometry.title).toBe('Editable report');
      expect(geometry.dark).toBe(true);
      expect(geometry.focused).toBe('dashboard-tile-collapse');
      await expect(await $('[data-testid="dashboard-tile-chart"]')).toExist();

      await browser.keys('Escape');
      await browser.waitUntil(async () => !(await dialog.isExisting()), {
        timeout: 5000,
        timeoutMsg: 'Escape did not close the dashboard tile fullscreen dialog',
      });
      const restoredFocus = await browser.execute(
        () => (document.activeElement as HTMLElement | null)?.dataset.testid,
      );
      expect(restoredFocus).toBe('dashboard-tile-expand');

      await $('[data-testid="dashboard-tile-edit"]').click();
      const drawer = await $('[data-testid="widget-editor-drawer"]');
      await drawer.waitForDisplayed({ timeout: 5000 });
      await replaceDashboardSql('SELECT * FROM e2e_missing_table_for_o03');
      await $('[data-testid="widget-editor-save"]').click();
      await drawer.waitForDisplayed({ reverse: true, timeout: 10000 });

      const dashboard = await invokeBackend<{
        widgets: Array<{ id: string; workflowId: string }>;
      }>('get_dashboard', { id: DASHBOARD_ID });
      const widget = dashboard.widgets[0];
      if (!widget) throw new Error('the dashboard widget disappeared before its error run');
      let latestStatus = '';
      await browser.waitUntil(
        async () => {
          const runIndex = await invokeBackend<Array<{ id: string; status: string }>>(
            'list_widget_runs',
            { dashboardId: DASHBOARD_ID, widgetId: widget.id, limit: 1 },
          );
          latestStatus = runIndex[0]?.status ?? '';
          return latestStatus === 'error';
        },
        { timeout: 15000, timeoutMsg: 'the SQL failure did not reach the persisted run index' },
      );
      expect(latestStatus).toBe('error');
      const tile = await $('[data-testid="dashboard-tile"]');
      await browser.waitUntil(
        async () => (await tile.getText()).includes('Workflow SQL execution'),
        {
          timeout: 10000,
          timeoutMsg: 'the tile did not render the terminal workflow SQL error',
        },
      );
      expect(await $('[data-testid="dashboard-tile-expand"]').isExisting()).toBe(false);
      expect(await $('[data-testid="dashboard-tile-chart"]').isExisting()).toBe(false);
      expect(await $('[data-testid="dashboard-tile-table"]').isExisting()).toBe(false);
    } finally {
      await browser.setWindowSize(originalSize.width, originalSize.height);
    }
  });
});
