import { expect, browser, $ } from '@wdio/globals';
import { t } from '../i18n.js';
import {
  connectSeededPgInWorkspace,
  closeExtraWindows,
  executeSQL,
  openQueryTab,
  clickTableInSidebar,
  switchSubTab,
  waitForNewQueryButton,
  clickNavigatorRefresh,
} from '../helpers.js';

/**
 * Detail panel E2E tests.
 *
 * DP-001: Detail panel renders at window level (not inside DataTable border)
 * DP-002: Clicking a row shows its fields in the detail panel
 * DP-003: Editing a field in the detail panel updates the database
 * DP-004: Updated value is immediately visible in the data grid
 */

const TEST_TABLE = '_e2e_detail_panel';

describe('详情面板 (DP-001~DP-004)', () => {
  let mainWindow: string;

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    await connectSeededPgInWorkspace();
    await waitForNewQueryButton(20000);
    await browser.pause(1500);

    await openQueryTab();
    await executeSQL(`DROP TABLE IF EXISTS ${TEST_TABLE}`);
    await executeSQL(`
      CREATE TABLE ${TEST_TABLE} (
        id SERIAL PRIMARY KEY,
        name VARCHAR(100) NOT NULL,
        score INT NOT NULL DEFAULT 0,
        metadata JSONB DEFAULT '{}'::jsonb
      )
    `);
    await executeSQL(`
      INSERT INTO ${TEST_TABLE} (name, score, metadata) VALUES
        ('Alice', 100, '{"role":"admin"}'),
        ('Bob', 200, '{"role":"user"}')
    `);

    await clickNavigatorRefresh();
    await browser.pause(2000);
  });

  after(async () => {
    try {
      await browser.switchToWindow(mainWindow);
      await openQueryTab();
      await executeSQL(`DROP TABLE IF EXISTS ${TEST_TABLE}`);
    } catch {
      // best-effort cleanup
    }
    await closeExtraWindows(mainWindow);
  });

  it('打开表数据后应看到详情面板的折叠按钮 (DP-001)', async () => {
    await clickTableInSidebar(TEST_TABLE);
    await browser.pause(2000);
    await switchSubTab('data');

    await browser.waitUntil(async () => (await $('body').getText()).includes('Alice'), {
      timeout: 15000,
      timeoutMsg: 'Timed out waiting for table data to load',
    });

    // The detail panel toggle button should exist at the window level
    const toggleBtn = await $(`button[title="${t('detail.show')}"]`);
    await expect(toggleBtn).toBeExisting();
  });

  it('详情面板应在窗口右侧而不是表格内部 (DP-001)', async () => {
    // The toggle button should be a sibling of the main content area,
    // NOT inside the DataTable's rounded border container.
    const isWindowLevel = await browser.execute((showTitle) => {
      const btn = document.querySelector(`button[title="${showTitle}"]`);
      if (!btn) return false;
      // Walk up the DOM — the detail panel should NOT be inside
      // a container with rounded border (DataTable's wrapper).
      let parent = btn.parentElement;
      while (parent) {
        const cl = parent.className || '';
        if (cl.includes('rounded-md') && cl.includes('border-edge')) {
          return false;
        }
        parent = parent.parentElement;
      }
      return true;
    }, t('detail.show'));
    expect(isWindowLevel).toBe(true);
  });

  it('点击行后展开详情面板应显示该行各字段 (DP-002)', async () => {
    // Click a row to select it
    await browser.execute(() => {
      const span = document.querySelector('span[title="Alice"]');
      if (!span) return;
      // The row container is `data-dt-row-view` and carries `tabIndex={-1}` once
      // cell selection is on, so a `[tabindex="0"]` locator finds nothing. Clicking
      // the container itself still goes through `onRowSelect` (a click that lands
      // inside a cell would belong to the cell path instead).
      const row = span.closest('[data-dt-row-view]');
      if (row) row.dispatchEvent(new MouseEvent('click', { bubbles: true }));
    });
    await browser.pause(300);

    // Open the detail panel
    const toggleBtn = await $(`button[title="${t('detail.show')}"]`);
    await toggleBtn.click();
    await browser.pause(500);

    // The detail panel should now show the "详情" header
    const body = await $('body').getText();
    expect(body).toContain(t('detail.title'));

    // Should show field names from the table
    expect(body).toContain('name');
    expect(body).toContain('score');
  });

  it('详情面板中的字段应可编辑 (DP-003)', async () => {
    // The detail panel is the right-hand aside (w-72), not the schema tree.
    const panel = await $('aside.w-72');
    // Editable details now start in display mode; open the named field before
    // looking for its input (the React DetailPanel BUG-005 behavior).
    const opened = await browser.execute(() => {
      const label = document.querySelector('aside.w-72 span[title="name"]');
      const field = label?.closest('.selectable');
      const display = field?.querySelector<HTMLElement>('[role="button"]');
      display?.click();
      return display !== null && display !== undefined;
    });
    expect(opened).toBe(true);
    await browser.waitUntil(
      async () => {
        const inputs = await panel.$$('input');
        for (const input of inputs) if ((await input.getValue()) === 'Alice') return true;
        return false;
      },
      { timeout: 5000, timeoutMsg: 'name detail field did not enter edit mode' },
    );
    // InlineFieldEditor commits on Enter via a controlled input.
    const inputs = await panel.$$('input');
    const count = await inputs.length;
    let nameIdx = -1;
    for (let i = 0; i < count; i++) {
      if ((await inputs[i].getValue()) === 'Alice') {
        nameIdx = i;
        break;
      }
    }
    expect(nameIdx).toBeGreaterThanOrEqual(0);
    const nameInput = inputs[nameIdx];
    await nameInput.click();
    await nameInput.setValue('AliceEdited');
    await browser.pause(150);
    // Enter commits InlineFieldEditor for non-longtext fields (handleKeyDown);
    // a more deterministic trigger than relying on blur under WebKit.
    await browser.keys(['Enter']);
    await browser.pause(1500);
    // InlineFieldEditor Enter only stages a cell change in the store
    // (updateCell -> stageCellChange).  The pending-changes-bar is what flushes it.
    // Both steps must be WAITED on, not probed: an `isExisting()` poll silently
    // skips the commit when the bar has not mounted yet, DP-003 still passes (it
    // asserts nothing after locating the input) and the failure surfaces later on
    // DP-004's readback instead — where it points at the wrong cause.
    const commitBtn = await $('[data-testid="pending-commit"]');
    await commitBtn.waitForDisplayed({ timeout: 15000 });
    await commitBtn.click();
    const ok = await $('[data-testid="confirm-dialog-ok"]');
    await ok.waitForDisplayed({ timeout: 15000 });
    await ok.click();
    // The bar unmounts only once commitPendingChanges cleared the staged map,
    // so its disappearance is the real completion signal.
    // `waitForDisplayed({ reversed: true })` cannot express that here: on this
    // WebKit build it keeps polling the element handle after the node is
    // unmounted and only ever reports "still not displayed", so the wait timed
    // out even though the bar was gone within ~2s. Poll DOM absence instead.
    await browser.waitUntil(
      async () => (await $('[data-testid="pending-changes-bar"]').isExisting()) === false,
      { timeout: 20000, timeoutMsg: '提交后待提交变更条仍未消失' },
    );
  });

  it('编辑后的值应持久化到数据库 (DP-004)', async () => {
    await openQueryTab();
    await executeSQL(`SELECT name FROM ${TEST_TABLE} WHERE id = 1`);

    const body = await $('body').getText();
    expect(body).toContain('AliceEdited');
  });
});
