/**
 * E2E: 查询历史按 database 分组（next-move 测试计划 TS-QH-E01~E05）
 *
 * 走通：执行两条 SQL → 打开历史侧栏 → 默认「当前库」作用域（无分组头）→
 * 切换「全部」出现按库分组头 → 搜索过滤与作用域叠加 → 清空按钮存在。
 * 依赖 wdio.conf.ts 种下的 `本地 PostgreSQL`。
 */
import { expect, browser, $ } from '@wdio/globals';
import fs from 'node:fs';
import path from 'node:path';
import { t } from '../i18n.js';
import { seedDefaultPgConnection } from '../lib/testDataLifecycle.js';
import {
  captureJourneyStep,
  closeExtraWindows,
  connectBackend,
  disconnectBackend,
  emitCrossWindowEvent,
  executeSQL,
  executeSQLChecked,
  openQueryTab,
  openSeededPgConnectionWindow,
  releaseHeldSeededSession,
  setEditorContent,
} from '../helpers.js';

const MARKER_A = 'SELECT 123 AS qh_marker_a';
const MARKER_B = 'SELECT 456 AS qh_marker_b';
const E2E_THEME_MODE = process.env.E2E_THEME_MODE === 'light' ? 'light' : 'dark';

type TauriInternals = {
  invoke: (command: string, args: Record<string, unknown>) => Promise<unknown>;
};

async function getFavoritesRoot(): Promise<string> {
  const result = await browser.executeAsync((done: (result: unknown) => void) => {
    const internals = (window as Window & { __TAURI_INTERNALS__?: TauriInternals })
      .__TAURI_INTERNALS__;
    if (!internals) {
      done({ __error: 'Tauri IPC is unavailable' });
      return;
    }
    void internals
      .invoke('get_favorites_root', {})
      .then(done)
      .catch((error: unknown) => done({ __error: String(error) }));
  });
  if (result && typeof result === 'object' && '__error' in result) {
    throw new Error(String((result as { __error: unknown }).__error));
  }
  if (typeof result !== 'string') throw new Error('favorites root IPC did not return a path');
  return result;
}

async function openHistorySidebar() {
  // The toolbar collapses to icon-only on narrow panels, so the label lives in
  // `title` / `aria-label` instead of the button text — match the stable test id.
  const btn = await $('[data-testid="editor-history-toggle"]');
  await btn.waitForClickable({ timeout: 10000 });
  await btn.click();
  await browser.pause(500);
}

async function scopeButtonPressed(testid: string): Promise<boolean> {
  const btn = await $(`[data-testid="${testid}"]`);
  if (!(await btn.isExisting())) return false;
  return (await btn.getAttribute('aria-pressed')) === 'true';
}

async function historyItemCount(): Promise<number> {
  return await $$('[data-testid="query-history-item"]').length;
}

async function readEditorSql(): Promise<string> {
  return browser.execute(() => {
    const content = document.querySelector<HTMLElement>('[data-testid="sql-editor-content"]');
    const host = content?.closest('.cm-editor') as
      | (HTMLElement & {
          cmView?: {
            view?: {
              state?: {
                doc?: { toString?: () => string };
              };
            };
          };
        })
      | null;
    return host?.cmView?.view?.state?.doc?.toString?.() ?? content?.textContent ?? '';
  });
}

async function openFavoriteContextMenu(title: string): Promise<void> {
  const eventResult = await browser.execute((expectedTitle: string) => {
    const panel = document.querySelector('[data-testid="query-favorites-panel"]');
    const button = Array.from(panel?.querySelectorAll('button[title]') ?? []).find((button) =>
      button.textContent?.includes(expectedTitle),
    );
    const row = button?.parentElement;
    if (!row) return { found: false, defaultPrevented: false };
    const rect = row.getBoundingClientRect();
    const event = new MouseEvent('contextmenu', {
      bubbles: true,
      cancelable: true,
      button: 2,
      clientX: rect.left + rect.width / 2,
      clientY: rect.top + rect.height / 2,
    });
    row.dispatchEvent(event);
    return { found: true, defaultPrevented: event.defaultPrevented };
  }, title);
  expect(eventResult.found).toBe(true);
  expect(eventResult.defaultPrevented).toBe(true);
  try {
    await $('[data-testid="web-context-menu"]').waitForDisplayed({ timeout: 5000 });
  } catch {
    throw new Error(`favorite context menu did not open: ${JSON.stringify(eventResult)}`);
  }
}

async function selectQueryDatabase(database: string): Promise<void> {
  const selector = await $('[data-testid="query-context-database"]');
  await selector.waitForDisplayed({ timeout: 5000 });
  await selector.click();
  await selector.setValue(database);
  const optionIndex = await browser.execute(
    (expected: string) =>
      Array.from(document.querySelectorAll('[data-testid="select-option"]')).findIndex(
        (option) => option.textContent?.trim().replace(/\s*✓\s*$/, '') === expected,
      ),
    database,
  );
  if (optionIndex < 0) throw new Error(`database option ${database} was not offered`);
  const option = await $(`[data-testid="select-option"][data-option-idx="${optionIndex}"]`);
  await option.waitForDisplayed({ timeout: 5000 });
  await option.waitForClickable({ timeout: 5000 });
  await browser.execute((index: number) => {
    const target = document.querySelector<HTMLElement>(
      `[data-testid="select-option"][data-option-idx="${index}"]`,
    );
    if (!target) throw new Error(`database option ${index} disappeared before selection`);
    // The shared Select commits on mousedown; a WebDriver click in the quiet
    // macOS WebKit session only dispatched click and left the filter open.
    target.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true }));
  }, optionIndex);
  await browser.waitUntil(
    async () => {
      const activeSelector = await $('[data-testid="query-context-database"]');
      return (
        (await activeSelector.getValue()) === database &&
        (await activeSelector.getAttribute('aria-expanded')) !== 'true'
      );
    },
    { timeout: 15000, timeoutMsg: `query context did not switch to ${database}` },
  );
}

async function selectAnotherQueryDatabase(currentDatabase: string): Promise<string> {
  const selector = await $('[data-testid="query-context-database"]');
  await selector.waitForDisplayed({ timeout: 5000 });
  await selector.click();
  await browser.waitUntil(async () => (await $$('[role="option"]').length) > 1, {
    timeout: 8000,
    timeoutMsg: 'multi-database fixture should expose another database',
  });
  const otherDatabase = await browser.execute((current: string) => {
    const options = Array.from(document.querySelectorAll('[role="option"]'))
      .map((option) => option.textContent?.trim().replace(/\s*✓\s*$/, '') ?? '')
      .filter((value) => value && value !== current);
    return options[0] ?? null;
  }, currentDatabase);
  if (!otherDatabase) throw new Error('multi-database fixture offered no peer database');
  await selectQueryDatabase(otherDatabase);
  return otherDatabase;
}

async function clearQueryHistoryAfterReview(scope: 'current' | 'all' = 'all') {
  const scopeTestId = `history-scope-${scope}`;
  const scopeButton = await $(`[data-testid="${scopeTestId}"]`);
  if ((await scopeButton.isExisting()) && !(await scopeButtonPressed(scopeTestId))) {
    await scopeButton.click();
    await browser.waitUntil(async () => scopeButtonPressed(scopeTestId), {
      timeout: 5000,
      timeoutMsg: `history ${scope} scope did not activate`,
    });
  }
  const clearHistory = await $(`[aria-label="${t('query.clearHistory')}"]`);
  if (!(await clearHistory.isDisplayed().catch(() => false))) return;

  await clearHistory.click();
  const dialog = await $('[role="dialog"]');
  await dialog.waitForDisplayed({ timeout: 5000 });
  expect(await dialog.getText()).toContain(t('query.historyClearConfirm'));
  await $('[data-testid="confirm-dialog-ok"]').click();
  await browser.waitUntil(async () => (await historyItemCount()) === 0, {
    timeout: 5000,
    timeoutMsg: 'history did not clear after explicit confirmation',
  });
}

describe('查询历史 database 分组 (QH)', () => {
  let mainWindow: string;

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    const renderedDarkTheme = await browser.execute(() =>
      document.documentElement.classList.contains('dark'),
    );
    expect(renderedDarkTheme).toBe(E2E_THEME_MODE === 'dark');
    // A previous spec can leave a backend session for the seeded connection
    // bound to its (now dropped) worker database; openSeededPgConnectionWindow
    // would reuse that session, the marker records would land under a
    // database that never matches the UI's selected database, and the history
    // "current" scope would permanently fall back to grouped headers (QH-002).
    // Release the bootstrap session and unpin the UI profile so PostgreSQL
    // exposes its database selector. The dedicated worker database remains
    // disposable; this journey only runs read-only SELECT statements.
    try {
      await releaseHeldSeededSession();
    } catch {
      /* bootstrap session was already released */
    }
    await seedDefaultPgConnection(browser, null);
    await browser.execute(() => location.reload());
    await browser.pause(1000);
    await openSeededPgConnectionWindow(mainWindow);
    await openQueryTab();
    // The React connection opener may record its own session probe. Clear the
    // isolated E2E history before seeding the same four visible rows Native
    // uses, so layout screenshots compare an identical list shape.
    await openHistorySidebar();
    await clearQueryHistoryAfterReview('all');
    // 产生与 Native 夹具相同的四条带当前库上下文的历史记录。
    await executeSQLChecked('SELECT 999 AS fav_test');
    const currentScope = await $('[data-testid="history-scope-current"]');
    await currentScope.waitForDisplayed({ timeout: 5000 });
    await currentScope.click();
    await executeSQLChecked("SELECT 'main' AS current_database");
    await executeSQLChecked(MARKER_A);
    await executeSQLChecked(MARKER_B);
    await browser.waitUntil(async () => (await historyItemCount()) === 4, {
      timeout: 5000,
      timeoutMsg: 'query history should contain exactly four seeded rows',
    });
    await browser.waitUntil(async () => scopeButtonPressed('history-scope-current'), {
      timeout: 5000,
      timeoutMsg: 'query history should start in the current database scope',
    });
  });

  after(async () => {
    try {
      const sessionId = await connectBackend('conn_e2e_pg');
      if (sessionId) await disconnectBackend(sessionId);
    } finally {
      await closeExtraWindows(mainWindow);
    }
  });

  it('QH-001: 历史侧栏提供 当前库/全部 作用域切换', async () => {
    const cur = await $('[data-testid="history-scope-current"]');
    const all = await $('[data-testid="history-scope-all"]');
    await expect(cur).toBeDisplayed();
    await expect(all).toBeDisplayed();
    expect(await scopeButtonPressed('history-scope-current')).toBe(true);
    expect(await scopeButtonPressed('history-scope-all')).toBe(false);
    await captureJourneyStep('query-history-current-scope');
  });

  it('QH-002: 当前库作用域可见刚执行的记录，且无分组头', async () => {
    // Wait for the observable resolved state: the scope fallback (which
    // renders group headers + a hint inside the "current" scope) must be gone
    // before counting headers — counting against a still-resolving sidebar
    // races the history/database context update.
    await browser.waitUntil(
      async () =>
        !(await $('[data-testid="history-scope-fallback-hint"]')
          .isExisting()
          .catch(() => false)),
      {
        timeout: 10000,
        timeoutMsg:
          'history scope fallback still active — marker records did not resolve to the selected database',
      },
    );
    const body = await $('body').getText();
    expect(body).toContain('qh_marker_a');
    await captureJourneyStep('query-history-all-groups');
    expect(body).toContain('qh_marker_b');
    const headers = await $$('[data-testid="history-group-label"]');
    expect(headers.length).toBe(0);
  });

  it('QH-003: 切换「全部」后出现按库分组头，记录仍可见', async () => {
    await $('[data-testid="history-scope-all"]').click();
    await browser.pause(300);
    const headers = await $$('[data-testid="history-group-label"]');
    expect(headers.length).toBeGreaterThanOrEqual(1);
    const body = await $('body').getText();
    expect(body).toContain('qh_marker_a');
  });

  it('QH-004: 搜索过滤在全部作用域下生效，无命中显示空态', async () => {
    const search = await $(`input[aria-label="${t('query.searchHistory')}"]`);
    await search.setValue('qh_marker_b');
    await browser.pause(300);
    let body = await $('body').getText();
    expect(body).toContain('qh_marker_b');
    expect(body).not.toContain('qh_marker_a');

    await search.setValue('__no_such_marker__');
    await browser.pause(300);
    body = await $('body').getText();
    expect(body).toContain(t('query.noHistoryMatch'));
    await captureJourneyStep('query-history-no-match');
    await search.setValue('');
  });

  it('QH-005: 切回当前库作用域仍正常显示', async () => {
    await $('[data-testid="history-scope-current"]').click();
    await browser.pause(300);
    expect(await scopeButtonPressed('history-scope-current')).toBe(true);
    const body = await $('body').getText();
    expect(body).toContain('qh_marker_a');
    expect(body).toContain(t('query.database'));
    const resultsBeforeApply = await browser.execute(
      () => document.querySelector('[data-testid="query-results-host"]')?.textContent ?? '',
    );
    await setEditorContent('SELECT 321 AS qh_before_history_apply;');
    const historyRows = await $$('[data-testid="query-history-item"]');
    const historyRowIndex = await browser.execute(
      (sql: string) =>
        Array.from(document.querySelectorAll('[data-testid="query-history-item"]')).findIndex(
          (row) => row.textContent?.includes(sql),
        ),
      MARKER_B,
    );
    if (historyRowIndex < 0) throw new Error('history row for qh_marker_b was not rendered');
    await historyRows[historyRowIndex]!.click();
    await browser.waitUntil(async () => (await readEditorSql()).includes(MARKER_B), {
      timeout: 5000,
      timeoutMsg: 'clicking a history entry should restore its SQL draft',
    });
    expect(await readEditorSql()).toContain(MARKER_B);
    expect(
      await browser.execute(
        () => document.querySelector('[data-testid="query-results-host"]')?.textContent ?? '',
      ),
    ).toBe(resultsBeforeApply);
    await captureJourneyStep('query-history-current-scope-restored');
  });

  it('QH-006: 收藏侧栏展示当前连接的收藏并保留查询结果', async () => {
    const favoriteTitle = '我的测试收藏';
    await executeSQL('SELECT 999 AS fav_test');
    await emitCrossWindowEvent('menu:add-favorite');
    const title = await $('[data-testid="query-favorite-title-input"]');
    await title.waitForDisplayed({ timeout: 5000 });
    await title.setValue(favoriteTitle);
    await $('[data-testid="query-favorite-save"]').click();

    const history = await $('[data-testid="query-history-panel"]');
    if (await history.isDisplayed().catch(() => false)) {
      await $('[data-testid="editor-history-toggle"]').click();
      await history.waitForDisplayed({ reverse: true, timeout: 5000 });
    }
    await $('[data-testid="editor-favorites-toggle"]').click();
    await $('[data-testid="query-favorites-panel"]').waitForDisplayed({ timeout: 5000 });
    const body = await $('body').getText();
    expect(body).toContain(favoriteTitle);
    expect(body).toContain('SELECT 999 AS fav_test');
    await captureJourneyStep('query-favorites-current-state');

    const resultsBeforeActions = await browser.execute(
      () => document.querySelector('[data-testid="query-results-host"]')?.textContent ?? '',
    );
    await setEditorContent('SELECT 111 AS qh_before_favorite_apply;');
    await openFavoriteContextMenu(favoriteTitle);
    await $('[data-testid="web-context-item-apply-sql"]').click();
    await $('[data-testid="web-context-menu"]').waitForDisplayed({ reverse: true, timeout: 5000 });
    await browser.waitUntil(
      async () => (await readEditorSql()).includes('SELECT 999 AS fav_test'),
      { timeout: 5000, timeoutMsg: 'applying the favorite should restore its saved SQL' },
    );
    expect(await readEditorSql()).toContain('SELECT 999 AS fav_test');
    expect(
      await browser.execute(
        () => document.querySelector('[data-testid="query-results-host"]')?.textContent ?? '',
      ),
    ).toBe(resultsBeforeActions);

    await openFavoriteContextMenu(favoriteTitle);
    await $('[data-testid="web-context-item-delete"]').click();
    await $('[data-testid="web-context-menu"]').waitForDisplayed({ reverse: true, timeout: 5000 });
    await browser.waitUntil(
      async () =>
        !(await $('[data-testid="query-favorites-panel"]').getText()).includes(favoriteTitle),
      { timeout: 5000, timeoutMsg: 'deleting the saved favorite should remove its row' },
    );
    expect(await readEditorSql()).toContain('SELECT 999 AS fav_test');
    expect(
      await browser.execute(
        () => document.querySelector('[data-testid="query-results-host"]')?.textContent ?? '',
      ),
    ).toBe(resultsBeforeActions);
  });

  it('QH-007: 插入 SQL 片段时保留现有查询结果', async () => {
    const favorites = await $('[data-testid="query-favorites-panel"]');
    if (await favorites.isDisplayed().catch(() => false)) {
      await $('[data-testid="editor-favorites-toggle"]').click();
      await favorites.waitForDisplayed({ reverse: true, timeout: 5000 });
    }

    const snippets = await $('[data-testid="editor-snippets-button"]');
    await snippets.scrollIntoView({ block: 'center', inline: 'center' });
    await snippets.waitForClickable({ timeout: 5000 });
    await snippets.click();
    await $('[data-testid="web-context-menu"]').waitForDisplayed({ timeout: 5000 });
    await $('[data-testid="web-context-item-snippet-select-all"]').waitForDisplayed({
      timeout: 5000,
    });
    const snippetItems = await browser.execute(() =>
      Array.from(document.querySelectorAll('[data-testid^="web-context-item-snippet-"]')).map(
        (item) => item.getAttribute('data-testid'),
      ),
    );
    expect(snippetItems).toContain('web-context-item-snippet-select-all');

    const resultsBeforeInsert = await browser.execute(
      () => document.querySelector('[data-testid="query-results-host"]')?.textContent ?? '',
    );
    await setEditorContent('-- qh_snippet_insert_marker');
    await snippets.click();
    await $('[data-testid="web-context-menu"]').waitForDisplayed({ timeout: 5000 });
    await $('[data-testid="web-context-item-snippet-select-all"]').click();
    await browser.waitUntil(
      async () => {
        const sql = await readEditorSql();
        return sql.includes('-- qh_snippet_insert_marker') && sql.includes('FROM table_name');
      },
      { timeout: 5000, timeoutMsg: 'select-all snippet should be inserted into the draft' },
    );
    const sqlAfterInsert = await readEditorSql();
    expect(sqlAfterInsert).toContain('SELECT *');
    expect(sqlAfterInsert).toContain('WHERE condition');
    expect(
      await browser.execute(
        () => document.querySelector('[data-testid="query-results-host"]')?.textContent ?? '',
      ),
    ).toBe(resultsBeforeInsert);
    await captureJourneyStep('query-snippets-menu-current-state');
  });

  it('QH-008: 长历史列表在窄窗口仍可滚到末条', async () => {
    const originalSize = await browser.getWindowSize();
    try {
      const snippets = await $('[data-testid="editor-snippets-button"]');
      const snippetMenu = await $('[data-testid="web-context-menu"]');
      if (await snippetMenu.isDisplayed().catch(() => false)) await snippets.click();

      const favoritesPanel = await $('[data-testid="query-favorites-panel"]');
      if (await favoritesPanel.isDisplayed().catch(() => false)) {
        await $('[data-testid="editor-favorites-toggle"]').click();
        await favoritesPanel.waitForDisplayed({ reverse: true, timeout: 5000 });
      }
      const historyToggle = await $('[data-testid="editor-history-toggle"]');
      let historyPanel = await $('[data-testid="query-history-panel"]');
      if (!(await historyPanel.isDisplayed().catch(() => false))) {
        await historyToggle.click();
        await historyPanel.waitForDisplayed({ timeout: 5000 });
      }

      const clearHistory = await $(`[aria-label="${t('query.clearHistory')}"]`);
      if (await clearHistory.isDisplayed().catch(() => false)) {
        const databaseSelector = await $('[data-testid="query-context-database"]');
        const currentDatabase = await databaseSelector.getValue();
        const peerDatabase = await selectAnotherQueryDatabase(currentDatabase);
        expect(await databaseSelector.getValue()).toBe(peerDatabase);
        await executeSQLChecked('SELECT current_database() AS qh_scope_preserved;');
        const peerQueryResult = await browser.execute(
          () => document.querySelector('[data-testid="query-results-host"]')?.textContent ?? '',
        );
        expect(peerQueryResult).toContain(peerDatabase);
        await selectQueryDatabase(currentDatabase);
        await $('[data-testid="history-scope-all"]').click();
        await browser.waitUntil(async () => scopeButtonPressed('history-scope-all'), {
          timeout: 5000,
          timeoutMsg: 'all history scope did not activate',
        });
        const peerHistoryEntryExists = await browser.execute((database: string) => {
          const heading = Array.from(
            document.querySelectorAll<HTMLElement>('[data-testid="history-group-label"]'),
          ).find((item) => item.textContent?.trim().startsWith(database));
          return Array.from(
            heading?.parentElement?.querySelectorAll<HTMLElement>(
              '[data-testid="query-history-item"]',
            ) ?? [],
          ).some((item) => item.textContent?.includes('qh_scope_preserved'));
        }, peerDatabase);
        expect(peerHistoryEntryExists).toBe(true);
        await $('[data-testid="history-scope-current"]').click();
        await browser.waitUntil(async () => scopeButtonPressed('history-scope-current'), {
          timeout: 5000,
          timeoutMsg: 'current history scope did not activate',
        });
        const originalHistoryCount = await historyItemCount();
        await clearHistory.click();
        const dialog = await $('[role="dialog"]');
        await dialog.waitForDisplayed({ timeout: 5000 });
        expect(await historyItemCount()).toBe(originalHistoryCount);
        await browser.keys('Escape');
        await dialog.waitForDisplayed({ reverse: true, timeout: 5000 });
        expect(await historyItemCount()).toBe(originalHistoryCount);
        const focusAfterEscape = await browser.execute(() => {
          const active = document.activeElement;
          return active instanceof HTMLElement ? active.getAttribute('aria-label') : null;
        });
        expect(focusAfterEscape).toBe(t('query.clearHistory'));

        await clearHistory.click();
        await $('[role="dialog"]').waitForDisplayed({ timeout: 5000 });
        await $('[data-testid="confirm-dialog-cancel"]').click();
        await dialog.waitForDisplayed({ reverse: true, timeout: 5000 });
        expect(await historyItemCount()).toBe(originalHistoryCount);

        await clearHistory.click();
        await $('[role="dialog"]').waitForDisplayed({ timeout: 5000 });
        await $('[data-testid="confirm-dialog-ok"]').click();
        await browser.waitUntil(async () => (await historyItemCount()) === 1, {
          timeout: 5000,
          timeoutMsg: 'clearing the current database should preserve the peer history row',
        });
        await $('[data-testid="history-scope-fallback-hint"]').waitForDisplayed({ timeout: 5000 });
        expect(await $('[data-testid="query-history-panel"]').getText()).toContain(
          'qh_scope_preserved',
        );
        await $('[data-testid="history-scope-all"]').click();
        await browser.waitUntil(async () => scopeButtonPressed('history-scope-all'), {
          timeout: 5000,
          timeoutMsg: 'all history scope did not reactivate after clearing',
        });
        const preservedDatabaseRow = await $('[data-testid="query-history-item"]');
        await preservedDatabaseRow.waitForDisplayed({ timeout: 5000 });
        expect(await $('[data-testid="query-history-panel"]').getText()).toContain(
          'qh_scope_preserved',
        );
        await clearQueryHistoryAfterReview();
      }
      await historyToggle.click();
      await historyPanel.waitForDisplayed({ reverse: true, timeout: 5000 });

      for (let index = 0; index < 40; index += 1) {
        await executeSQLChecked(`SELECT ${index} AS qh_scroll_marker;`);
      }
      historyPanel = await $('[data-testid="query-history-panel"]');
      if (!(await historyPanel.isDisplayed().catch(() => false))) {
        await openHistorySidebar();
      }
      historyPanel = await $('[data-testid="query-history-panel"]');
      await historyPanel.waitForDisplayed({ timeout: 5000 });
      await browser.waitUntil(async () => (await historyItemCount()) === 40, {
        timeout: 10000,
        timeoutMsg: 'history should contain the 40 isolated scroll rows',
      });
      const currentScope = await $('[data-testid="history-scope-current"]');
      if (
        (await currentScope.isExisting()) &&
        !(await scopeButtonPressed('history-scope-current'))
      ) {
        await currentScope.click();
      }
      await browser.waitUntil(async () => scopeButtonPressed('history-scope-current'), {
        timeout: 5000,
        timeoutMsg: 'long-list measurements should use current database scope',
      });

      type Rect = { x: number; y: number; width: number; height: number };
      type Metrics = {
        viewport: { width: number; height: number; dpr: number };
        panel: Rect;
        overflowY: string;
        itemCount: number;
        scrollTop: number;
        scrollHeight: number;
        clientHeight: number;
        first: Rect;
        last: Rect;
        search: Rect;
        scope: Rect;
        firstFields: Array<{ text: string; rect: Rect }>;
      };
      const readMetrics = async (): Promise<Metrics> =>
        (await browser.execute(() => {
          const panel = document.querySelector<HTMLElement>('[data-testid="query-history-panel"]');
          if (!panel) throw new Error('query history panel is not mounted');
          const items = Array.from(
            panel.querySelectorAll<HTMLElement>('[data-testid="query-history-item"]'),
          );
          const search = panel.querySelector<HTMLInputElement>('input[aria-label]');
          const scope = panel.querySelector<HTMLElement>('[data-testid="history-scope-current"]');
          const rect = (element: Element | null): Rect => {
            if (!(element instanceof HTMLElement)) throw new Error('history control is missing');
            const bounds = element.getBoundingClientRect();
            return { x: bounds.x, y: bounds.y, width: bounds.width, height: bounds.height };
          };
          if (items.length === 0 || !search || !scope) {
            throw new Error('history long-list controls are incomplete');
          }
          const computed = window.getComputedStyle(panel);
          return {
            viewport: {
              width: window.innerWidth,
              height: window.innerHeight,
              dpr: window.devicePixelRatio || 1,
            },
            panel: rect(panel),
            overflowY: computed.overflowY,
            itemCount: items.length,
            scrollTop: panel.scrollTop,
            scrollHeight: panel.scrollHeight,
            clientHeight: panel.clientHeight,
            first: rect(items[0]),
            last: rect(items[items.length - 1]),
            search: rect(search.parentElement),
            scope: rect(scope.parentElement),
            firstFields: Array.from(items[0].querySelectorAll<HTMLElement>('div, span'))
              .map((field) => ({ text: (field.textContent ?? '').trim(), rect: rect(field) }))
              .filter((field) => field.text.length > 0),
          };
        })) as Metrics;

      for (const [width, height] of [
        [960, 640],
        [760, 640],
      ] as const) {
        await browser.setWindowSize(width, height);
        await browser.pause(350);
        await browser.execute(() => {
          const panel = document.querySelector<HTMLElement>('[data-testid="query-history-panel"]');
          if (panel) panel.scrollTop = 0;
        });
        const before = await readMetrics();
        expect(before.itemCount).toBe(40);
        expect(before.viewport.width).toBeLessThanOrEqual(width);
        expect(before.overflowY).toMatch(/auto|scroll/);
        expect(before.scrollHeight).toBeGreaterThan(before.clientHeight);
        expect(before.last.y).toBeGreaterThan(before.panel.y + before.panel.height);

        const scrolledTo = await browser.execute(() => {
          const panel = document.querySelector<HTMLElement>('[data-testid="query-history-panel"]');
          if (!panel) throw new Error('query history panel is not mounted');
          panel.scrollTop = panel.scrollHeight;
          return panel.scrollTop;
        });
        expect(scrolledTo).toBeGreaterThan(0);
        await browser.pause(150);
        const after = await readMetrics();
        expect(after.scrollTop).toBeGreaterThan(0);
        expect(after.first.y).toBeLessThan(before.first.y);
        expect(after.last.y + after.last.height).toBeLessThanOrEqual(
          after.panel.y + after.panel.height + 1,
        );
        expect(after.search.y).toBeLessThan(before.panel.y);
        expect(after.scope.y).toBeLessThan(before.panel.y);
        console.log(
          `QH React/Tauri ${E2E_THEME_MODE === 'dark' ? 'Dark' : 'Light'} long-list geometry ${JSON.stringify(
            {
              requestedViewport: `${width}x${height}`,
              before,
              after,
            },
          )}`,
        );
      }
    } finally {
      await browser.setWindowSize(originalSize.width, originalSize.height);
      await browser.pause(250);
    }
  });

  it('QH-009: 收藏侧栏刷新可读取外部新增的 SQL 文件', async () => {
    const historyPanel = await $('[data-testid="query-history-panel"]');
    if (await historyPanel.isDisplayed().catch(() => false)) {
      await $('[data-testid="editor-history-toggle"]').click();
      await historyPanel.waitForDisplayed({ reverse: true, timeout: 5000 });
    }

    const setFavoritesPanelVisible = async (visible: boolean) => {
      const isVisible = await browser.execute(
        () => document.querySelector('[data-testid="query-favorites-panel"]') !== null,
      );
      if (isVisible === visible) return;
      const triggered = await browser.execute(() => {
        const toggle = document.querySelector<HTMLButtonElement>(
          '[data-testid="editor-favorites-toggle"]',
        );
        if (!toggle || toggle.disabled) return false;
        toggle.click();
        return true;
      });
      expect(triggered).toBe(true);
      await browser.waitUntil(
        async () =>
          (await browser.execute(
            () => document.querySelector('[data-testid="query-favorites-panel"]') !== null,
          )) === visible,
        {
          timeout: 5000,
          timeoutMsg: `favorites panel did not become ${visible ? 'visible' : 'hidden'}`,
        },
      );
    };
    const favoritesPanelText = async () =>
      browser.execute(
        () => document.querySelector('[data-testid="query-favorites-panel"]')?.textContent ?? '',
      );
    await setFavoritesPanelVisible(true);
    await browser.waitUntil(
      async () => (await favoritesPanelText()).includes(t('query.noFavorites')),
      { timeout: 5000, timeoutMsg: 'isolated favorites panel should start empty' },
    );

    const favoritesRoot = path.resolve(await getFavoritesRoot());
    const appDataDir = path.dirname(favoritesRoot);
    const allowedE2eDataDir = path.resolve(process.cwd(), 'e2e');
    const appDataName = path.basename(appDataDir);
    if (
      path.dirname(appDataDir) !== allowedE2eDataDir ||
      !(appDataName === '.app-data' || /^\.app-data-port\d+$/.test(appDataName))
    ) {
      throw new Error('refusing to modify a favorites folder outside the isolated E2E profile');
    }

    const title = 'qh_external_synced_favorite';
    const favoriteFile = path.join(favoritesRoot, '01ARZ3NDEKTSV4RRFFQ69G5FAV.sql');
    fs.mkdirSync(favoritesRoot, { recursive: true });
    if (fs.existsSync(favoriteFile)) throw new Error('isolated favorite fixture already exists');
    fs.writeFileSync(
      favoriteFile,
      [
        `-- title: ${title}`,
        '-- connectionId: conn_e2e_pg',
        '-- createdAt: 2026-12-20T00:00:00Z',
        '-- updatedAt: 2026-12-20T00:00:00Z',
        'SELECT 314 AS qh_external_favorite;',
        '',
      ].join('\n'),
      'utf8',
    );

    try {
      expect(await favoritesPanelText()).not.toContain(title);
      await $('[data-testid="favorites-refresh"]').click();
      await browser.waitUntil(async () => (await favoritesPanelText()).includes(title), {
        timeout: 5000,
        timeoutMsg: 'manual favorite refresh did not read the external SQL file',
      });

      await setFavoritesPanelVisible(false);
      await setFavoritesPanelVisible(true);
      await browser.waitUntil(async () => (await favoritesPanelText()).includes(title), {
        timeout: 5000,
        timeoutMsg: 'reopening the favorites panel did not rescan the external SQL file',
      });
    } finally {
      fs.rmSync(favoriteFile, { force: true });
      if (
        await browser.execute(
          () => document.querySelector('[data-testid="query-favorites-panel"]') !== null,
        )
      ) {
        await $('[data-testid="favorites-refresh"]')
          .click()
          .catch(() => undefined);
      }
    }
  });
});
