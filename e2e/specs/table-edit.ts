import { execFileSync } from 'node:child_process';
import { expect, browser, $, $$ } from '@wdio/globals';
import { t } from '../i18n.js';
import { closeWorkspacePanels } from '../lib/testDataLifecycle.js';
import {
  E2E_PG_CONNECTION_ID,
  connectSeededPgInWorkspace,
  closeExtraWindows,
  executeSQLChecked,
  invokeBackend,
  openQueryTab,
  clickTableInSidebar,
  switchSubTab,
  doubleClickCellByText,
  waitForEditInput,
  confirmWebDialog,
  waitForNewQueryButton,
  waitForTableInSidebar,
  setSafeMode,
} from '../helpers.js';

/**
 * Table data editing E2E tests.
 *
 * Approach: WKWebView's WebDriver doesn't support keyboard input into
 * React controlled inputs reliably, so we use a hybrid strategy:
 * - UI interaction tests (double-click to edit, input rendering) use WebDriver
 * - Value mutations use the Zustand store API exposed at window.__tableDataStore
 * - Keyboard commit/cancel use dispatchEvent which React's root listener catches
 * - Database verification uses SQL queries through the query tab
 *
 * Requires a PostgreSQL connection (seeded by wdio.conf.ts before hook).
 */

const TEST_TABLE = '_e2e_edit_test';

async function readFixtureValue(sql: string): Promise<string> {
  const connections =
    await invokeBackend<Array<{ id: string; database?: string }>>('get_connections');
  const database = connections.find(
    (connection) => connection.id === E2E_PG_CONNECTION_ID,
  )?.database;
  if (!database) throw new Error('The isolated table-edit worker database is unavailable');
  return execFileSync(
    'psql',
    [
      '-h',
      process.env.E2E_PG_HOST || '127.0.0.1',
      '-p',
      process.env.E2E_PG_PORT || '5432',
      '-U',
      process.env.E2E_PG_USER || process.env.PG_USER || 'wuxiaolong',
      '-d',
      database,
      '-qAt',
      '-v',
      'ON_ERROR_STOP=1',
      '-c',
      sql,
    ],
    {
      encoding: 'utf8',
      env: {
        ...process.env,
        PGPASSWORD: process.env.E2E_PG_PASSWORD || process.env.PG_PASSWORD || '',
      },
    },
  ).trim();
}

async function visibleCellValue(column: string): Promise<string> {
  return browser.execute((columnName: string) => {
    const cell = Array.from(
      document.querySelectorAll<HTMLElement>('[data-testid="data-table-cell"]'),
    ).find(
      (element) =>
        element.getAttribute('data-dt-col') === columnName && element.offsetParent !== null,
    );
    return (cell?.textContent ?? '').trim();
  }, column);
}

async function commitInlineValue(value: string) {
  const input = await waitForEditInput();
  await input.clearValue();
  await input.setValue(value);
  await browser.pause(300);
  expect(await input.getValue()).toBe(value);
  await browser.execute(() => {
    const editor = document.querySelector(
      '[data-testid="table-edit-input"]',
    ) as HTMLInputElement | null;
    editor?.blur();
  });
}

describe('表数据编辑 (DE-002~DE-005)', () => {
  let mainWindow: string;
  let queryTabLabel: string;

  // Each query tab owns a retained physical session. These checks need one
  // fixture editor, not a new editor for each SELECT/UPDATE (which eventually
  // exhausts the runtime's connected-editor/physical connection quota).
  async function activateFixtureQuery() {
    const tabs = await $$('[data-testid="panel-tab-select"]');
    for (const tab of tabs) {
      if ((await tab.getAttribute('aria-label')) !== queryTabLabel) continue;
      await tab.scrollIntoView({ block: 'center' });
      await tab.click();
      await $('[data-testid="editor-execute-button"]').waitForDisplayed({ timeout: 10000 });
      return;
    }
    throw new Error('The table-edit fixture query tab is no longer available');
  }

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    await setSafeMode(false);
    await connectSeededPgInWorkspace();
    await waitForNewQueryButton(20000);
    await browser.pause(1500);

    await openQueryTab();
    const activeQueryTab = await $('[data-testid="panel-tab-select"][aria-selected="true"]');
    const label = await activeQueryTab.getAttribute('aria-label');
    if (!label) throw new Error('The table-edit fixture query tab has no label');
    queryTabLabel = label;
    // Checked DDL: a swallowed backend error (stale session bound to a
    // replaced worker DB) used to surface only as a 20s
    // `waitForTableInSidebar` timeout with no hint of the real cause.
    await executeSQLChecked(`DROP TABLE IF EXISTS ${TEST_TABLE}`);
    await executeSQLChecked(
      `CREATE TABLE ${TEST_TABLE} (
        id SERIAL PRIMARY KEY,
        name VARCHAR(100) NOT NULL,
        score INT NOT NULL DEFAULT 0 CHECK (score >= 0)
      )`,
    );
    await executeSQLChecked(
      `INSERT INTO ${TEST_TABLE} (name, score) VALUES
        ('Alice', 100),
        ('Bob', 200),
        ('Charlie', 300)`,
    );
    // Let the query result/state update settle before refreshing the
    // virtualized schema tree on a cold WebKit run.
    await browser.pause(1200);

    const refreshBtn = await $('[data-testid="navigator-refresh"]');
    await refreshBtn.waitForDisplayed({ timeout: 10000 });
    await refreshBtn.click();
    await waitForTableInSidebar(TEST_TABLE);
  });

  after(async () => {
    try {
      await browser.switchToWindow(mainWindow);
      await activateFixtureQuery();
      await executeSQLChecked(`DROP TABLE IF EXISTS ${TEST_TABLE}`);
    } catch {
      // best-effort cleanup
    }
    await setSafeMode(true);
    await closeExtraWindows(mainWindow);
    await closeWorkspacePanels(browser);
  });

  it('应能在侧边栏看到测试表并打开数据标签', async () => {
    await clickTableInSidebar(TEST_TABLE);
    await browser.pause(2000);

    await $('[data-testid="sub-tab-data"]').waitForDisplayed({ timeout: 8000 });

    // Virtual table rows use absolute positioning so getText() may not capture cell values.
    // Verify table loaded by checking the status bar row count.
    await browser.waitUntil(
      async () => {
        const body = await $('body').getText();
        return (
          body.includes(t('common.selectAll')) && (body.includes('1-') || body.includes('Alice'))
        );
      },
      { timeout: 15000, timeoutMsg: 'Timed out waiting for table data to load' },
    );
  });

  it('Safe Mode 下表数据编辑仍遵循当前表编辑权限 (DE-002b)', async () => {
    await setSafeMode(true);
    await clickTableInSidebar(TEST_TABLE);
    await switchSubTab('data');
    await browser.pause(700);

    await doubleClickCellByText('Alice');
    await browser.pause(500);

    // Safe Mode gates query execution; the current TableView contract keeps
    // table editing available when the connection itself is writable.
    const inputPresent = await browser.execute(
      () => !!document.querySelector('[data-testid="table-edit-input"]'),
    );
    expect(inputPresent).toBe(true);

    await browser.execute(() => {
      const input = document.querySelector('[data-testid="table-edit-input"]');
      input?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    });

    await setSafeMode(false);
    await browser.pause(700);
  });

  it('双击单元格应进入编辑模式并显示当前值 (DE-002)', async () => {
    await doubleClickCellByText('Alice');

    const input = await waitForEditInput();
    await expect(input).toBeDisplayed();

    const val = await input.getValue();
    expect(val).toBe('Alice');

    await browser.execute(() => {
      const el = document.querySelector('[data-testid="table-edit-input"]') as HTMLInputElement;
      el?.dispatchEvent(
        new KeyboardEvent('keydown', { key: 'Escape', code: 'Escape', bubbles: true }),
      );
    });
    await browser.pause(500);

    const inputGone = await browser.execute(
      () => !document.querySelector('[data-testid="table-edit-input"]'),
    );
    expect(inputGone).toBe(true);
  });

  it('编辑应暂存、可预览 SQL，并支持回滚与提交 (DE-006~DE-008)', async () => {
    await doubleClickCellByText('Alice');
    await commitInlineValue('AliceStaged');

    const pendingBar = await $('[data-testid="pending-changes-bar"]');
    await pendingBar.waitForDisplayed({ timeout: 8000 });
    await expect(await $('[data-testid="pending-preview"]')).toBeDisplayed();
    await expect(await $('[data-testid="pending-commit"]')).toBeDisplayed();
    await expect(await $('[data-testid="pending-rollback"]')).toBeDisplayed();

    await $('[data-testid="pending-preview"]').click();
    const preview = await $('[data-testid="pending-plan-dialog"]');
    await preview.waitForDisplayed({ timeout: 8000 });
    expect((await preview.getText()).toUpperCase()).toContain('UPDATE');
    expect(await preview.getText()).toContain('AliceStaged');
    const previewButtons = await preview.$$('button');
    const previewButtonCount = await previewButtons.length;
    await previewButtons[previewButtonCount - 1].click();
    await preview.waitForDisplayed({ reverse: true, timeout: 5000 });

    await $('[data-testid="pending-rollback"]').click();
    await $('[data-testid="pending-changes-bar"]').waitForDisplayed({
      reverse: true,
      timeout: 8000,
    });
    // Rollback reloads the table asynchronously. Wait for the restored row
    // state before starting the next edit, otherwise the reload can replace
    // the newly staged change.
    await browser.waitUntil(
      async () =>
        await $('[data-testid="table-filter-toggle"]')
          .isEnabled()
          .catch(() => false),
      { timeout: 15000, timeoutMsg: '等待回滚后的表数据重新加载' },
    );

    // Stage a second value and commit it through the confirmation dialog.
    await doubleClickCellByText('Alice');
    await commitInlineValue('AliceCommitted');
    const commitPendingBar = await $('[data-testid="pending-changes-bar"]');
    await commitPendingBar.waitForDisplayed({ timeout: 8000 });
    await browser.waitUntil(
      async () => (await commitPendingBar.getAttribute('aria-busy')) !== 'true',
      { timeout: 8000, timeoutMsg: '等待暂存修改进入可提交状态' },
    );
    await $('[data-testid="pending-commit"]').click();
    await confirmWebDialog();
    await $('[data-testid="pending-changes-bar"]').waitForDisplayed({
      reverse: true,
      timeout: 10000,
    });

    await activateFixtureQuery();
    await executeSQLChecked(`SELECT name FROM ${TEST_TABLE} WHERE id = 1`);
    expect(await $('body').getText()).toContain('AliceCommitted');
  });

  it('手动事务应在事务结束时对外可见，并保留约束失败草稿直到回滚', async () => {
    let manualTransactionOpen = false;
    try {
      await clickTableInSidebar(TEST_TABLE);
      await switchSubTab('data');
      const initialName = String(
        await readFixtureValue(`SELECT name FROM ${TEST_TABLE} WHERE id = 1`),
      );

      // A table edit and its staged commit must use the table's retained Runtime
      // session. An independently opened Runtime session therefore continues to
      // see the previously committed value until the manual transaction ends.
      await $('[data-testid="table-tx-begin"]').click();
      manualTransactionOpen = true;
      await $('[data-testid="table-tx-commit"]').waitForDisplayed({ timeout: 10000 });
      await doubleClickCellByText(initialName);
      await commitInlineValue('AliceRolledBack');
      await $('[data-testid="pending-commit"]').click();
      await confirmWebDialog();
      await $('[data-testid="pending-changes-bar"]').waitForDisplayed({
        reverse: true,
        timeout: 10000,
      });
      expect(await readFixtureValue(`SELECT name FROM ${TEST_TABLE} WHERE id = 1`)).toBe(
        initialName,
      );

      await clickTableInSidebar(TEST_TABLE);
      await $('[data-testid="table-tx-rollback"]').click();
      await $('[data-testid="table-tx-begin"]').waitForDisplayed({ timeout: 10000 });
      manualTransactionOpen = false;
      await browser.waitUntil(async () => (await visibleCellValue('name')) === initialName, {
        timeout: 10000,
        timeoutMsg: 'Manual transaction rollback did not reload the committed table value',
      });
      expect(await readFixtureValue(`SELECT name FROM ${TEST_TABLE} WHERE id = 1`)).toBe(
        initialName,
      );

      // A successful table write stays invisible to the independent session
      // after the staged batch applies, then becomes visible after Tx Commit.
      await $('[data-testid="table-tx-begin"]').click();
      manualTransactionOpen = true;
      await $('[data-testid="table-tx-commit"]').waitForDisplayed({ timeout: 10000 });
      await doubleClickCellByText(initialName);
      await commitInlineValue('AliceManualCommitted');
      await $('[data-testid="pending-commit"]').click();
      await confirmWebDialog();
      await $('[data-testid="pending-changes-bar"]').waitForDisplayed({
        reverse: true,
        timeout: 10000,
      });
      expect(await readFixtureValue(`SELECT name FROM ${TEST_TABLE} WHERE id = 1`)).toBe(
        initialName,
      );
      await clickTableInSidebar(TEST_TABLE);
      await $('[data-testid="table-tx-commit"]').click();
      await $('[data-testid="table-tx-begin"]').waitForDisplayed({ timeout: 10000 });
      manualTransactionOpen = false;
      expect(await readFixtureValue(`SELECT name FROM ${TEST_TABLE} WHERE id = 1`)).toBe(
        'AliceManualCommitted',
      );

      // A constraint error leaves the staged value visible, while the database
      // and its independent reader still show the committed score.
      await $('[data-testid="table-tx-begin"]').click();
      manualTransactionOpen = true;
      await $('[data-testid="table-tx-commit"]').waitForDisplayed({ timeout: 10000 });
      await doubleClickCellByText('100');
      await commitInlineValue('-1');
      const pendingBar = await $('[data-testid="pending-changes-bar"]');
      await $('[data-testid="pending-commit"]').click();
      await confirmWebDialog();
      await $('[data-testid="copyable-error-message"]').waitForDisplayed({ timeout: 10000 });
      await expect(pendingBar).toBeDisplayed();
      expect(await readFixtureValue(`SELECT score FROM ${TEST_TABLE} WHERE id = 1`)).toBe('100');

      await clickTableInSidebar(TEST_TABLE);
      await $('[data-testid="table-tx-rollback"]').click();
      await $('[data-testid="table-tx-begin"]').waitForDisplayed({ timeout: 10000 });
      manualTransactionOpen = false;
      const pendingRollback = await $('[data-testid="pending-rollback"]');
      if (await pendingRollback.isDisplayed().catch(() => false)) {
        await pendingRollback.waitForEnabled({ timeout: 10000 });
        await pendingRollback.click();
        await $('[data-testid="pending-changes-bar"]').waitForDisplayed({
          reverse: true,
          timeout: 10000,
        });
      }
      expect(await readFixtureValue(`SELECT score FROM ${TEST_TABLE} WHERE id = 1`)).toBe('100');
    } finally {
      if (manualTransactionOpen) {
        await clickTableInSidebar(TEST_TABLE).catch(() => {});
        const rollback = await $('[data-testid="table-tx-rollback"]');
        if (await rollback.isDisplayed().catch(() => false)) {
          await rollback.click().catch(() => {});
          await $('[data-testid="table-tx-begin"]')
            .waitForDisplayed({ timeout: 5000 })
            .catch(() => {});
        }
      }
      const pendingRollback = await $('[data-testid="pending-rollback"]');
      if (await pendingRollback.isDisplayed().catch(() => false)) {
        await pendingRollback.click().catch(() => {});
      }
    }
  });

  it('约束拒绝更新后保留草稿，并且回滚不写入数据库', async () => {
    await clickTableInSidebar(TEST_TABLE);
    await switchSubTab('data');
    await doubleClickCellByText('100');
    await commitInlineValue('-1');

    const pendingBar = await $('[data-testid="pending-changes-bar"]');
    await pendingBar.waitForDisplayed({ timeout: 8000 });
    await $('[data-testid="pending-commit"]').click();
    await confirmWebDialog();

    await $('[data-testid="copyable-error-message"]').waitForDisplayed({ timeout: 10000 });
    expect(await $('body').getText()).toContain(t('tableData.errorPendingHint'));
    await expect(pendingBar).toBeDisplayed();

    await activateFixtureQuery();
    await executeSQLChecked(`SELECT score FROM ${TEST_TABLE} WHERE id = 1`);
    expect(await $('body').getText()).toContain('100');

    await clickTableInSidebar(TEST_TABLE);
    await switchSubTab('data');
    await $('[data-testid="pending-rollback"]').click();
    await pendingBar.waitForDisplayed({ reverse: true, timeout: 10000 });
    await browser.waitUntil(
      async () =>
        (await browser.execute(() => {
          const cell = Array.from(
            document.querySelectorAll<HTMLElement>(
              '[data-testid="data-table-cell"][data-dt-col="score"]',
            ),
          ).find((element) => element.offsetParent !== null);
          return (cell?.textContent ?? '').trim();
        })) === '100',
      { timeout: 10000, timeoutMsg: 'Rollback did not restore the constrained value' },
    );
  });

  it('通过 SQL 更新后刷新应在 UI 中显示新值 (DE-003)', async () => {
    await activateFixtureQuery();
    await executeSQLChecked(`UPDATE ${TEST_TABLE} SET name = 'AliceUpdated' WHERE id = 1`);
    await browser.pause(500);

    // Verify the update persisted via SELECT query
    await executeSQLChecked(`SELECT name FROM ${TEST_TABLE} WHERE id = 1`);
    await browser.pause(1000);

    const body = await $('body').getText();
    expect(body).toContain('AliceUpdated');
  });

  it('更新后的数据应持久化到数据库 (DE-004)', async () => {
    await activateFixtureQuery();
    await executeSQLChecked(`SELECT name FROM ${TEST_TABLE} WHERE id = 1`);

    const body = await $('body').getText();
    expect(body).toContain('AliceUpdated');
  });

  it('更新数值字段应正确保存到数据库 (DE-003b)', async () => {
    await activateFixtureQuery();
    await executeSQLChecked(`UPDATE ${TEST_TABLE} SET score = 999 WHERE name = 'Bob'`);
    await executeSQLChecked(`SELECT score FROM ${TEST_TABLE} WHERE name = 'Bob'`);
    const body = await $('body').getText();
    expect(body).toContain('999');
  });

  it('Escape 取消编辑不应修改数据 (DE-005)', async () => {
    await clickTableInSidebar(TEST_TABLE);
    await browser.pause(1500);
    await switchSubTab('data');

    await browser.waitUntil(async () => (await $('body').getText()).includes('Charlie'), {
      timeout: 10000,
      timeoutMsg: 'Timed out waiting for table data to load',
    });

    await doubleClickCellByText('Charlie');
    await waitForEditInput();

    // Cancel the edit
    await browser.execute(() => {
      const el = document.querySelector('[data-testid="table-edit-input"]') as HTMLInputElement;
      el?.dispatchEvent(
        new KeyboardEvent('keydown', { key: 'Escape', code: 'Escape', bubbles: true }),
      );
    });
    await browser.pause(500);

    // Charlie should still be there
    const cellAfter = await $('[data-testid="data-table-cell"] span[title="Charlie"]');
    await expect(cellAfter).toBeDisplayed();

    // Verify DB wasn't changed
    await activateFixtureQuery();
    await executeSQLChecked(`SELECT name FROM ${TEST_TABLE} WHERE id = 3`);
    const body = await $('body').getText();
    expect(body).toContain('Charlie');
    expect(body).not.toContain('CharlieBlur');
  });
});
