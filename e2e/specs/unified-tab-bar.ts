import { expect, browser, $, $$ } from '@wdio/globals';
import { t } from '../i18n.js';
import {
  captureJourneyStep,
  connectSeededPgInWorkspace,
  openQueryTab,
  setEditorContent,
  clickTableInSidebar,
  waitForSchemaTreeLoaded,
  waitForNewQueryButton,
} from '../helpers.js';

/**
 * Unified Tab Bar architecture tests.
 * Verifies that the ContentView renders panels from panelStore correctly,
 * including tab bar rendering, toolbar adaptation, and cross-panel switching.
 *
 * Requires a PostgreSQL connection (seeded by wdio.conf.ts before hook).
 */
describe('统一 Tab Bar (UTB-001~UTB-008)', () => {
  before(async () => {
    await connectSeededPgInWorkspace();
    await browser.pause(1500);
  });

  it('工具栏应显示新建查询按钮 (UTB-001)', async () => {
    const newQueryBtn = await waitForNewQueryButton();
    await expect(newQueryBtn).toBeDisplayed();
  });

  it('点击表后应在 tab bar 中显示 tab (UTB-002)', async () => {
    const tableName = 'product';
    await clickTableInSidebar(tableName);
    await browser.pause(1000);

    const body = await $('body').getText();
    expect(body).toContain(tableName);
    await captureJourneyStep('tab-bar-table-tab');
  });

  it('新建查询应创建查询 tab (UTB-003)', async () => {
    await openQueryTab();
    await browser.pause(500);

    const body = await $('body').getText();
    const hasQueryTab = body.includes('Query') || body.includes('查询');
    expect(hasQueryTab).toBe(true);
    await captureJourneyStep('tab-bar-query-tab');
  });

  it('关闭 tab 后 tab bar 更新 (UTB-004)', async () => {
    const tabsBefore = await browser.execute(() => {
      const closeBtns = document.querySelectorAll('[data-testid="panel-tab-close"]');
      return closeBtns.length;
    });

    if (tabsBefore > 0) {
      await browser.execute(() => {
        const closeBtn = document.querySelector('[data-testid="panel-tab-close"]') as HTMLElement;
        if (closeBtn) closeBtn.click();
      });
      await browser.pause(500);

      const tabsAfter = await browser.execute(() => {
        const closeBtns = document.querySelectorAll('[data-testid="panel-tab-close"]');
        return closeBtns.length;
      });
      expect(tabsAfter).toBeLessThan(tabsBefore);
    }
  });

  it('空状态应显示工作区首页 (UTB-005)', async () => {
    await browser.execute(() => {
      const closeBtns = document.querySelectorAll('[data-testid="panel-tab-close"]');
      closeBtns.forEach((btn) => (btn as HTMLElement).click());
    });
    await browser.pause(500);

    const home = await $('[data-testid="connection-workspace-home"]');
    await expect(home).toBeDisplayed();
    await captureJourneyStep('tab-bar-empty-home');
  });

  it('多个 tab 可以来回切换 (UTB-006)', async () => {
    await connectSeededPgInWorkspace();
    await openQueryTab();
    const tableName = 'product';
    await clickTableInSidebar(tableName);
    await browser.pause(500);
    expect(await $('body').getText()).toContain(tableName);

    await openQueryTab();
    await browser.pause(500);

    const tabs = await $$('[data-testid="panel-tab"]');
    for (const tab of tabs) {
      const text = await tab.getText();
      if (text.includes(tableName)) {
        await (await tab.$('button')).click();
        await browser.pause(500);
        break;
      }
    }
    expect(await $('body').getText()).toContain(tableName);
    await captureJourneyStep('tab-bar-switch-to-table');

    for (const tab of tabs) {
      const text = await tab.getText();
      if (/Query|查询/i.test(text)) {
        await (await tab.$('button')).click();
        await browser.pause(500);
        break;
      }
    }
    const bodyQuery = await $('body').getText();
    expect(bodyQuery.includes('Query') || bodyQuery.includes('查询')).toBe(true);
    await captureJourneyStep('tab-bar-switch-to-query');
  });

  // ── closing a tab whose query is still running ────────────────
  //
  // The contract is an *order*, not just an outcome: ask the user first, and
  // only after the statement has actually stopped may the tab (and the session
  // behind it) be released. Both directions are asserted below, because a prompt
  // that appears but does not gate anything is indistinguishable from no prompt.

  /** Tab count, read from the tab bar itself rather than from store internals. */
  const tabCount = () =>
    browser.execute(() => document.querySelectorAll('[data-testid="panel-tab"]').length);

  /** Close every tab, leaving the workspace empty for the case that follows. */
  const closeAllTabs = async () => {
    await browser.execute(() => {
      document.querySelectorAll('[data-testid="panel-tab-close"]').forEach((btn) => {
        if (btn instanceof HTMLElement) btn.click();
      });
    });
    await browser.waitUntil(async () => (await tabCount()) === 0, {
      timeout: 15000,
      timeoutMsg: 'tabs did not close while emptying the tab bar',
    });
  };

  it('关闭活动查询后回到原表，最后一个标签关闭后回焦首页', async () => {
    await closeAllTabs();
    await clickTableInSidebar('product');
    const tableTab = '[role="tab"][aria-label*="product"]';
    await $(tableTab).waitForDisplayed();
    const geometry = await browser.execute(() => {
      const bar = document.querySelector('[data-testid="panel-tab-bar"]');
      const content = bar?.nextElementSibling;
      if (!bar || !content) throw new Error('Missing tab bar or panel content');
      const tabBounds = bar.getBoundingClientRect();
      const contentBounds = content.getBoundingClientRect();
      return {
        height: tabBounds.height,
        contentGap: contentBounds.top - tabBounds.bottom,
        contentHeight: contentBounds.height,
        dark: document.documentElement.classList.contains('dark'),
      };
    });
    expect(geometry.height).toBe(48);
    expect(geometry.contentGap).toBe(0);
    expect(geometry.contentHeight).toBeGreaterThan(0);
    if (process.env.E2E_THEME_MODE === 'light') expect(geometry.dark).toBe(false);
    const fixtureRowIsVisible = () =>
      browser.execute(
        () =>
          document.body.innerText.includes('Widget') && document.body.innerText.includes('Gadget'),
      );
    await browser.waitUntil(fixtureRowIsVisible, {
      timeoutMsg: 'The seeded table rows did not render',
    });
    const clickWorkspaceAction = (testId: string) =>
      browser.execute((id) => {
        const button = document.querySelector<HTMLButtonElement>(`[data-testid="${id}"]`);
        if (!button) throw new Error(`Missing workspace action ${id}`);
        button.click();
      }, testId);
    await clickWorkspaceAction('workspace-nav-dashboard');
    await browser.waitUntil(async () => !(await fixtureRowIsVisible()), {
      timeoutMsg: 'Table rows remained visible in Dashboard',
    });
    await clickWorkspaceAction('workspace-nav-databases');
    await browser.waitUntil(fixtureRowIsVisible, {
      timeoutMsg: 'The table was not restored from Dashboard',
    });
    await clickWorkspaceAction('workspace-nav-settings');
    await $('[data-testid="settings-page"]').waitForDisplayed();
    await clickWorkspaceAction('settings-back');
    await browser.waitUntil(fixtureRowIsVisible, {
      timeoutMsg: 'The table was not restored from Settings',
    });

    await openQueryTab();
    expect(await tabCount()).toBe(2);
    expect(await fixtureRowIsVisible()).toBe(false);

    const closeActiveTab = () =>
      browser.execute(() => {
        const activeTab = document.querySelector('[role="tab"][aria-selected="true"]');
        const close = activeTab
          ?.closest('[data-testid="panel-tab"]')
          ?.querySelector<HTMLButtonElement>('[data-testid="panel-tab-close"]');
        if (!close) throw new Error('The active tab has no close button');
        close.focus();
        close.click();
      });

    await closeActiveTab();
    await browser.waitUntil(
      () =>
        browser.execute(
          (selector) =>
            document.activeElement?.matches(`${selector}[aria-selected="true"]`) === true &&
            document.querySelectorAll('[role="tab"]').length === 1,
          tableTab,
        ),
      {
        timeoutMsg: 'The original table tab did not regain focus',
      },
    );
    await browser.waitUntil(fixtureRowIsVisible, {
      timeoutMsg: 'The seeded table rows did not return',
    });

    await closeActiveTab();
    await browser.waitUntil(
      () =>
        browser.execute(
          () =>
            document.activeElement?.matches('[data-testid="home-quick-new-query"]') === true &&
            document.querySelector('[data-testid="panel-tab-bar"]') === null,
        ),
      {
        timeoutMsg: 'The connection home action did not regain focus',
      },
    );
  });

  function workspaceDivider(selector: string, axis: 'x' | 'y') {
    const move = (delta: number) =>
      browser.execute(
        (target, direction, pixels) => {
          const handle = document.querySelector(target);
          if (!(handle instanceof HTMLElement)) throw new Error('Missing workspace divider');
          // WebDriver sends mouse events. Emulate capture only on the current
          // divider, since a synthetic PointerEvent cannot acquire it.
          let captured: number | undefined;
          handle.setPointerCapture = (id) => {
            captured = id;
          };
          handle.hasPointerCapture = (id) => captured === id;
          handle.releasePointerCapture = () => {
            captured = undefined;
          };
          const bounds = handle.getBoundingClientRect();
          const point = (offset: number) => ({
            clientX: bounds.left + (direction === 'x' ? offset : 0),
            clientY: bounds.top + (direction === 'y' ? offset : 0),
            pointerId: 1,
            button: 0,
            bubbles: true,
          });
          handle.dispatchEvent(new PointerEvent('pointerdown', point(0)));
          handle.dispatchEvent(new PointerEvent('pointermove', point(pixels)));
        },
        selector,
        axis,
        delta,
      );
    const finish = (end: 'pointerup' | 'pointercancel') =>
      browser.execute(
        (target, type) => {
          const handle = document.querySelector(target);
          if (!(handle instanceof HTMLElement)) throw new Error('Missing workspace divider');
          handle.dispatchEvent(new PointerEvent(type, { pointerId: 1, bubbles: true }));
          for (const name of ['setPointerCapture', 'hasPointerCapture', 'releasePointerCapture']) {
            Reflect.deleteProperty(handle, name);
          }
        },
        selector,
        end,
      );
    return { move, finish };
  }

  it('分隔线实时调整宽度，取消恢复，松手后保留', async () => {
    await closeAllTabs();
    await clickTableInSidebar('product');
    const readLayout = () =>
      browser.execute(() => {
        const navigator = document.querySelector('[data-testid="connection-navigator-aside"]');
        const strip = document.querySelector('[data-testid="panel-tab-bar"]');
        if (!navigator || !strip) throw new Error('Missing navigator or tab strip');
        const bounds = navigator.getBoundingClientRect();
        return {
          width: bounds.width,
          rail: bounds.left,
          left: strip.getBoundingClientRect().left,
          stored: localStorage.getItem('resize:connection-sidebar-width'),
        };
      });
    const { move, finish } = workspaceDivider(
      '[data-testid="connection-navigator-aside"] + div',
      'x',
    );
    const waitForWidth = (expected: number) =>
      browser.waitUntil(async () => (await readLayout()).width === expected, {
        timeoutMsg: `Navigator did not reach ${expected}px`,
      });

    const original = await readLayout();
    try {
      await move(280 - original.width);
      await waitForWidth(280);
      await finish('pointerup');
      const start = await readLayout();

      await move(80);
      await waitForWidth(360);
      expect(await readLayout()).toEqual({ ...start, width: 360, left: start.left + 80 });
      await finish('pointercancel');
      await waitForWidth(280);
      expect(await readLayout()).toEqual(start);

      await move(80);
      await waitForWidth(360);
      await finish('pointerup');
      expect(await readLayout()).toEqual({
        ...start,
        width: 360,
        left: start.left + 80,
        stored: '360',
      });
      console.info(
        `[unified-tab-bar] divider baseline rail=${start.rail}, tab strip x=${start.left}`,
      );
    } finally {
      await finish('pointercancel');
      await move(original.width - (await readLayout()).width);
      await waitForWidth(original.width);
      await finish('pointerup');
      await browser.execute((saved) => {
        const key = 'resize:connection-sidebar-width';
        if (saved === null) localStorage.removeItem(key);
        else localStorage.setItem(key, saved);
      }, original.stored);
    }
  });

  it('查询结果纵向分栏调整后保留真实结果', async () => {
    await closeAllTabs();
    const savedHeight = await browser.execute(() => {
      const key = 'resize:query-editor-height';
      const previous = localStorage.getItem(key);
      localStorage.removeItem(key);
      return previous;
    });
    try {
      await openQueryTab();
      // Match the ordered Native query-results-layout SQLite fixture.
      await setEditorContent(`SELECT id, CASE id
        WHEN 1 THEN 'fixture-ada'
        WHEN 2 THEN 'fixture-lin'
        ELSE 'split-row-' || lpad(id::text, 2, '0')
        END AS customer_name
        FROM generate_series(1, 96) AS rows(id) ORDER BY id`);
      await $('[data-testid="editor-execute-button"]').click();
      const grid = await $('[data-testid="result-grid-scroll"]');
      await grid.waitForDisplayed();
      await browser.waitUntil(async () => (await grid.getText()).includes('fixture-ada'));

      const layout = () =>
        browser.execute(() => {
          const editor = document.querySelector('[data-testid="query-editor-host"]');
          const result = document.querySelector('[data-testid="query-results-host"]');
          const handle = document.querySelector('[title="Drag to resize editor"]');
          if (!editor || !result || !handle) throw new Error('Missing editor, results or divider');
          return {
            editor: editor.getBoundingClientRect().height,
            result: result.getBoundingClientRect().height,
            divider: handle.getBoundingClientRect().height,
            saved: localStorage.getItem('resize:query-editor-height'),
          };
        });
      const start = await layout();
      const delta = start.editor >= 180 ? -80 : -50;
      const { move, finish } = workspaceDivider('[title="Drag to resize editor"]', 'y');
      expect(start.saved).toBeNull();
      expect(start.divider).toBe(6);
      await move(delta);
      const preview = await (async () => {
        try {
          await browser.waitUntil(
            async () => Math.abs((await layout()).editor - start.editor - delta) <= 1,
          );
          return await layout();
        } catch (error) {
          await finish('pointercancel');
          throw error;
        }
      })();
      await finish('pointerup');
      expect(preview.result).toBeGreaterThan(start.result);
      expect(preview.saved).toBe(start.saved);
      expect(Number((await layout()).saved)).toBe(Math.round(preview.editor));
      const resizedRows = await grid.getText();
      expect(resizedRows).toContain('fixture-ada');
      expect(resizedRows).toContain('fixture-lin');
      console.info(
        `[unified-tab-bar] query split: editor ${start.editor}→${preview.editor}, results ${start.result}→${preview.result}`,
      );

      await openQueryTab();
      expect(await $('[data-testid="result-grid-scroll"]').isExisting()).toBe(false);
      await setEditorContent('SELECT * FROM missing_split_fixture');
      await $('[data-testid="editor-execute-button"]').click();
      await $('[data-testid="query-error-message"]').waitForDisplayed();
      expect(await $('[data-testid="result-grid-scroll"]').isExisting()).toBe(false);

      await browser.execute(() => {
        const firstTab = document.querySelector<HTMLButtonElement>(
          '[data-testid="panel-tab-select"]',
        );
        if (!firstTab) throw new Error('Missing successful query tab');
        firstTab.click();
      });
      await browser.waitUntil(async () => {
        const restored = await $('[data-testid="result-grid-scroll"]');
        return (await restored.isExisting()) && (await restored.getText()).includes('fixture-ada');
      });
      expect(await $('[data-testid="query-error-message"]').isExisting()).toBe(false);
      expect(Math.abs((await layout()).editor - preview.editor)).toBeLessThanOrEqual(1);
    } finally {
      await browser.execute((saved) => {
        const key = 'resize:query-editor-height';
        if (saved === null) localStorage.removeItem(key);
        else localStorage.setItem(key, saved);
      }, savedHeight);
      await closeAllTabs();
    }
  });

  it('标签溢出时 Home / End 切换并滚动到目标标签', async () => {
    await closeAllTabs();
    await clickTableInSidebar('product');
    const newQuery = '[data-testid="conn-toolbar-new-query"]';
    for (let count = 2; count <= 13; count += 1) {
      await browser.execute((selector) => {
        const button = document.querySelector<HTMLButtonElement>(selector);
        if (!button || button.disabled) throw new Error('New Query is unavailable');
        button.click();
      }, newQuery);
      await browser.waitUntil(async () => (await tabCount()) === count);
    }

    const tabList = '[data-testid="panel-tab-bar"] [role="tablist"]';
    const metrics = await browser.execute((selector) => {
      const list = document.querySelector(selector);
      if (!list) throw new Error('The workspace tab list is missing');
      return { viewport: window.innerWidth, visible: list.clientWidth, total: list.scrollWidth };
    }, tabList);
    expect(metrics.total).toBeGreaterThan(metrics.visible);

    for (const key of ['Home', 'End'] as const) {
      await browser.execute(
        (selector, name) => {
          const selected = document.querySelector<HTMLButtonElement>(
            `${selector} [aria-selected="true"]`,
          );
          if (!selected) throw new Error('No selected workspace tab');
          selected.focus();
          selected.dispatchEvent(new KeyboardEvent('keydown', { key: name, bubbles: true }));
        },
        tabList,
        key,
      );
      await browser.waitUntil(
        () =>
          browser.execute(
            (selector, name) => {
              const list = document.querySelector(selector);
              const tabs = list?.querySelectorAll('[role="tab"]');
              const expected = name === 'Home' ? tabs?.[0] : tabs?.[tabs.length - 1];
              if (
                !list ||
                !expected ||
                document.activeElement !== expected ||
                expected.getAttribute('aria-selected') !== 'true'
              )
                return false;
              const bounds = list.getBoundingClientRect();
              const selected = expected.getBoundingClientRect();
              return selected.left >= bounds.left - 1 && selected.right <= bounds.right + 1;
            },
            tabList,
            key,
          ),
        { timeoutMsg: `${key} did not focus and reveal the expected tab` },
      );
    }
    console.info(
      `[unified-tab-bar] viewport=${metrics.viewport}, strip=${metrics.visible}, tabs=${metrics.total}`,
    );
    await closeAllTabs();
  });

  /** Start a statement that outlives the test's next few actions. */
  const startLongRunningQuery = async () => {
    await openQueryTab();
    await setEditorContent('SELECT pg_sleep(30)');
    const execBtn = await $('[data-testid="editor-execute-button"]');
    await execBtn.waitForDisplayed({ timeout: 10000 });
    await execBtn.click();
    const stopBtn = await $('[data-testid="editor-stop-button"]');
    await stopBtn.waitForDisplayed({
      timeout: 15000,
      timeoutMsg: 'the long-running query never started (stop button never appeared)',
    });
    // Waiting for *displayed* is not enough: the button is rendered from the
    // click that starts the run, while it only becomes clickable once the
    // runtime handed back the execution id. Waiting for the enabled state is
    // what "there is a statement running that can be stopped" means.
    await browser.waitUntil(
      async () =>
        browser.execute(() => {
          const btn = document.querySelector('[data-testid="editor-stop-button"]');
          return btn instanceof HTMLButtonElement && !btn.disabled;
        }),
      {
        timeout: 15000,
        timeoutMsg: 'the running query never became cancellable (stop button stayed disabled)',
      },
    );
  };

  /** What the app was showing when the close flow did not finish: the failure is
   * only diagnosable if the state at that moment is in the report. */
  const closeDiagnostics = async () => {
    const tabState = await browser.execute(() => ({
      tabs: document.querySelectorAll('[data-testid="panel-tab-close"]').length,
      dialog: document.querySelector('[data-testid="confirm-dialog-ok"]') != null,
      canStop: (() => {
        const btn = document.querySelector('[data-testid="editor-stop-button"]');
        return btn instanceof HTMLButtonElement && !btn.disabled;
      })(),
      text: (document.body.innerText || '').replace(/\s+/g, ' ').slice(0, 300),
    }));
    return JSON.stringify(tabState);
  };

  it('关闭正在执行的 tab 要先确认，确认后先停语句再关闭 (UTB-007)', async () => {
    await closeAllTabs();
    await startLongRunningQuery();
    expect(await tabCount()).toBe(1);

    // The user clicks the tab's X while the statement is still running. In-page
    // clicks are used throughout because the tab close button and the dialog
    // button both disappear as soon as they are acted on, and a protocol-level
    // click on a transient node has wedged the WebDriver session before.
    await browser.execute(() => {
      const btn = document.querySelector('[data-testid="panel-tab-close"]');
      if (btn instanceof HTMLElement) btn.click();
    });

    const ok = await $('[data-testid="confirm-dialog-ok"]');
    await ok.waitForDisplayed({
      timeout: 5000,
      timeoutMsg: 'closing a tab with a running query did not ask the user',
    });
    // Nothing was destroyed to make the prompt appear: the tab is still there,
    // and so is the running statement behind it.
    expect(await tabCount()).toBe(1);
    expect(
      await browser.execute(
        () => document.querySelector('[data-testid="editor-stop-button"]') != null,
      ),
    ).toBe(true);
    await captureJourneyStep('tab-close-running-ask');

    await browser.execute(() => {
      const btn = document.querySelector('[data-testid="confirm-dialog-ok"]');
      if (btn instanceof HTMLElement) btn.click();
    });

    // The tab can only disappear once the store saw the statement reach a
    // terminal state, which is exactly the order this feature is about.
    try {
      await browser.waitUntil(async () => (await tabCount()) === 0, {
        timeout: 20000,
        timeoutMsg: 'the tab did not close after the user confirmed stopping the query',
      });
    } catch (error) {
      const state = await closeDiagnostics();
      throw new Error(`${(error as Error).message} — app state: ${state}`);
    }
    expect(
      await browser.execute(
        () => document.querySelector('[data-testid="editor-stop-button"]') == null,
      ),
    ).toBe(true);
    await captureJourneyStep('tab-close-running-done');
  });

  it('拒绝关闭正在执行的 tab 时，tab 与语句都必须保留 (UTB-008)', async () => {
    await closeAllTabs();
    await startLongRunningQuery();
    expect(await tabCount()).toBe(1);

    await browser.execute(() => {
      const btn = document.querySelector('[data-testid="panel-tab-close"]');
      if (btn instanceof HTMLElement) btn.click();
    });
    const cancel = await $('[data-testid="confirm-dialog-cancel"]');
    await cancel.waitForDisplayed({ timeout: 5000 });
    await browser.execute(() => {
      const btn = document.querySelector('[data-testid="confirm-dialog-cancel"]');
      if (btn instanceof HTMLElement) btn.click();
    });
    await browser.pause(500);

    // Declining changes nothing at all: same tab, same still-running statement.
    expect(await tabCount()).toBe(1);
    expect(
      await browser.execute(
        () => document.querySelector('[data-testid="editor-stop-button"]') != null,
      ),
    ).toBe(true);
    expect(
      await browser.execute(
        () => document.querySelector('[data-testid="confirm-dialog-ok"]') == null,
      ),
    ).toBe(true);
    await captureJourneyStep('tab-close-running-declined');

    // Leave the suite clean: stop the statement, then close the tab for real.
    await browser.execute(() => {
      const btn = document.querySelector('[data-testid="editor-stop-button"]');
      if (btn instanceof HTMLElement) btn.click();
    });
    await browser.waitUntil(
      async () =>
        browser.execute(() => document.querySelector('[data-testid="editor-stop-button"]') == null),
      { timeout: 20000, timeoutMsg: 'the cancelled query never reported a terminal state' },
    );
    await closeAllTabs();
  });
});
