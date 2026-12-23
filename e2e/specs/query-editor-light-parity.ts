import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { createRequire } from 'node:module';
import { expect, browser } from '@wdio/globals';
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

type SqliteFile = {
  exec(sql: string): void;
  close(): void;
};

const Sqlite = createRequire(import.meta.url)('better-sqlite3') as new (file: string) => SqliteFile;
const THEME_MODE: 'light' | 'dark' = process.env.E2E_THEME_MODE === 'dark' ? 'dark' : 'light';
const root = fs.mkdtempSync(path.join(os.tmpdir(), `datazen-query-editor-${THEME_MODE}-parity-`));
const dbPath = path.join(root, 'query-editor.sqlite');
const connectionId = `query_editor_${THEME_MODE}_${Date.now().toString(36)}`;
const connectionName = `Query Editor ${THEME_MODE} ${Date.now().toString(36)}`;
const screenshotDirectory = process.env.DATAZEN_QUERY_EDITOR_PARITY_DIR;
const query = ['SELECT', '  id,', '  customer_name', 'FROM customers', 'WHERE id = 1'].join('\n');

describe(`Query editor ${THEME_MODE} parity capture`, () => {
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
        editorFontSize: 14,
        editorFontFamily: 'monospace',
        theme: { ...theme, mode: THEME_MODE, packId: null },
      },
    });

    const sqlite = new Sqlite(dbPath);
    try {
      sqlite.exec(
        "CREATE TABLE customers (id INTEGER PRIMARY KEY, customer_name TEXT NOT NULL); INSERT INTO customers VALUES (1, 'Fixture Customer')",
      );
    } finally {
      sqlite.close();
    }

    await invokeBackend('save_connection', {
      config: {
        id: connectionId,
        name: connectionName,
        databaseType: 'sqlite',
        host: '',
        port: 0,
        username: '',
        password: '',
        database: dbPath,
        group: 'E2E',
        sslMode: 'disable',
        readOnly: true,
      },
    });
    await browser.execute(() => location.reload());
    await openConnectionsWorkspace();
    expect(await clickCardConnectButton(connectionName)).toBe(true);
    await waitForConnectionToolbar();
    await expandConnectedConnectionInNavigator(connectionName);
    await openQueryTab();
    await setEditorContent(query);
  });

  after(async () => {
    await closeExtraWindows(mainWindow).catch(() => {});
    await browser.switchToWindow(mainWindow).catch(() => {});
    await invokeBackend('delete_connection', { id: connectionId }).catch(() => undefined);
    if (originalSettings) {
      await invokeBackend('save_host_settings', { settings: originalSettings }).catch(
        () => undefined,
      );
    }
    await browser.execute(() => location.reload()).catch(() => undefined);
    fs.rmSync(root, { recursive: true, force: true });
  });

  it(`captures editor, gutter and toolbar geometry for the shared ${THEME_MODE} fixture`, async () => {
    const snapshot = await browser.execute(() => {
      const rect = (element: Element | null | undefined) => {
        if (!element) return null;
        const { x, y, width, height } = element.getBoundingClientRect();
        return [x, y, width, height].map((value) => Math.round(value * 100) / 100);
      };
      const host = document.querySelector('[data-testid="query-editor-host"]');
      const toolbar = document.querySelector<HTMLElement>('[data-testid="query-editor-toolbar"]');
      const editor = host?.querySelector<HTMLElement>('[data-testid="sql-editor"]');
      const content = editor?.querySelector('[data-testid="sql-editor-content"]');
      const view = editor as
        | (HTMLElement & {
            cmView?: { view?: { state?: { doc?: { toString(): string } } } };
          })
        | null
        | undefined;
      return {
        viewport: { width: window.innerWidth, height: window.innerHeight },
        darkTheme: document.documentElement.classList.contains('dark'),
        host: rect(host),
        toolbar: rect(toolbar),
        toolbarViewport: toolbar
          ? {
              clientWidth: toolbar.clientWidth,
              scrollWidth: toolbar.scrollWidth,
              scrollLeft: toolbar.scrollLeft,
            }
          : null,
        toolbarActions: toolbar
          ? Array.from(toolbar.querySelectorAll<HTMLElement>('[data-testid]')).map((element) => ({
              id: element.dataset.testid ?? '',
              rect: rect(element),
            }))
          : [],
        editor: rect(editor),
        gutter: rect(editor?.querySelector('.cm-gutters')),
        lineNumbers: rect(editor?.querySelector('.cm-lineNumbers')),
        content: rect(content),
        firstLine: rect(editor?.querySelector('.cm-line')),
        execute: rect(document.querySelector('[data-testid="editor-execute-button"]')),
        format: rect(document.querySelector('[data-testid="editor-format-button"]')),
        document: view?.cmView?.view?.state?.doc?.toString() ?? null,
      };
    });
    expect(snapshot.viewport).toEqual({ width: 960, height: 720 });
    expect(snapshot.darkTheme).toBe(THEME_MODE === 'dark');
    expect(snapshot.document).toBe(query);
    expect(snapshot.editor).not.toBeNull();
    expect(snapshot.toolbar).not.toBeNull();
    expect(snapshot.gutter).not.toBeNull();
    expect(snapshot.lineNumbers).not.toBeNull();
    expect(snapshot.execute).not.toBeNull();
    expect(snapshot.format).not.toBeNull();
    expect(snapshot.toolbarActions.map((action) => action.id)).toContain('editor-save-button');
    const editorHeight = snapshot.editor?.[3] ?? 0;
    const hostHeight = snapshot.host?.[3] ?? 0;
    const gutterHeight = snapshot.gutter?.[3] ?? 0;
    const gutterWidth = snapshot.gutter?.[2] ?? 0;
    const toolbarRight = (snapshot.toolbar?.[0] ?? 0) + (snapshot.toolbar?.[2] ?? 0);
    for (const action of snapshot.toolbarActions) {
      const right = (action.rect?.[0] ?? Number.POSITIVE_INFINITY) + (action.rect?.[2] ?? 0);
      expect(right).toBeLessThanOrEqual(toolbarRight + 0.5);
    }
    expect(editorHeight).toBeGreaterThan(400);
    expect(gutterWidth).toBeLessThan(24);
    expect(Math.abs(hostHeight - gutterHeight)).toBeLessThan(2);

    if (screenshotDirectory) {
      fs.mkdirSync(screenshotDirectory, { recursive: true });
      await browser.saveScreenshot(
        path.join(screenshotDirectory, `react-query-editor-${THEME_MODE}-960x720.png`),
      );
      fs.writeFileSync(
        path.join(screenshotDirectory, `react-query-editor-${THEME_MODE}-960x720.json`),
        `${JSON.stringify({ ...snapshot, themeMode: THEME_MODE }, null, 2)}\n`,
      );
    }
  });

  it('keeps literal Find marks on the visible scrolled editor rows', async () => {
    const sql = [
      "SELECT 'needle' AS first_tag;",
      ...Array.from({ length: 90 }, (_, index) => `-- gap line ${index}`),
      "SELECT 'needle' AS last_tag;",
    ].join('\n');
    const dbBefore = fs.readFileSync(dbPath);
    await browser.setWindowSize(960, 640);
    await browser.waitUntil(
      async () =>
        (await browser.execute(() => [window.innerWidth, window.innerHeight])).join('x') ===
        '960x640',
      {
        timeout: 5000,
        timeoutMsg: 'React Find viewport did not match the Native 960x640 fixture',
      },
    );
    await setEditorContent(sql);
    await browser.keys(['Meta', 'f']);
    const searchInput = await browser.$('.cm-search input[name="search"]');
    await searchInput.waitForDisplayed({ timeout: 3000 });
    await searchInput.setValue('needle');

    const readMetrics = () =>
      browser.execute(() => {
        const editor = document.querySelector('[data-testid="sql-editor"]') as
          | (HTMLElement & {
              cmView?: { view?: { state?: { doc?: { toString(): string } } } };
            })
          | null;
        const scroller = editor?.querySelector<HTMLElement>('.cm-scroller');
        const search = editor?.querySelector<HTMLInputElement>('.cm-search input[name="search"]');
        const firstLine = editor?.querySelector<HTMLElement>('.cm-line');
        if (!editor || !scroller || !search) return null;
        const viewport = scroller.getBoundingClientRect();
        const visibleMatches = Array.from(editor.querySelectorAll<HTMLElement>('.cm-searchMatch'))
          .filter((match) => {
            const rect = match.getBoundingClientRect();
            return rect.bottom > viewport.top && rect.top < viewport.bottom;
          })
          .map((match) => match.textContent ?? '');
        const visibleLines = Array.from(editor.querySelectorAll<HTMLElement>('.cm-line'))
          .filter((line) => {
            const rect = line.getBoundingClientRect();
            return rect.bottom > viewport.top && rect.top < viewport.bottom;
          })
          .map((line) => line.textContent ?? '');
        return {
          viewport: [window.innerWidth, window.innerHeight],
          lineHeight: firstLine?.getBoundingClientRect().height ?? null,
          computedLineHeight: firstLine ? getComputedStyle(firstLine).lineHeight : null,
          document: editor.cmView?.view?.state?.doc?.toString() ?? null,
          scrollTop: scroller.scrollTop,
          maxScroll: scroller.scrollHeight - scroller.clientHeight,
          searchValue: search.value,
          searchFocused: document.activeElement === search,
          visibleMatches,
          visibleLines,
        };
      });

    await browser.execute(() => {
      const scroller = document.querySelector<HTMLElement>(
        '[data-testid="sql-editor"] .cm-scroller',
      );
      if (scroller) scroller.scrollTop = scroller.scrollHeight;
    });
    await browser.waitUntil(
      async () => {
        const metrics = await readMetrics();
        return Boolean(
          metrics &&
            metrics.scrollTop > 0 &&
            metrics.maxScroll - metrics.scrollTop <= 2 &&
            metrics.visibleLines.some((line) => line.includes('last_tag')) &&
            metrics.visibleMatches.includes('needle'),
        );
      },
      {
        timeout: 5000,
        timeoutMsg: 'React Find did not keep the final passive match visible after scrolling',
      },
    );

    const metrics = await readMetrics();
    expect(metrics?.viewport).toEqual([960, 640]);
    expect(metrics?.document).toBe(sql);
    expect(metrics?.searchValue).toBe('needle');
    expect(metrics?.searchFocused).toBe(true);
    expect(metrics?.visibleLines.some((line) => line.includes('last_tag'))).toBe(true);
    expect(metrics?.visibleMatches).toContain('needle');
    expect(fs.readFileSync(dbPath)).toEqual(dbBefore);
    if (screenshotDirectory) {
      fs.mkdirSync(screenshotDirectory, { recursive: true });
      await browser.saveScreenshot(
        path.join(screenshotDirectory, `react-query-editor-find-scrolled-${THEME_MODE}.png`),
      );
      fs.writeFileSync(
        path.join(screenshotDirectory, `react-query-editor-find-scrolled-${THEME_MODE}.json`),
        `${JSON.stringify({ ...metrics, themeMode: THEME_MODE }, null, 2)}\n`,
      );
    }

    await browser.keys(['Escape']);
    await browser.waitUntil(async () => !(await browser.$('.cm-search').isExisting()), {
      timeout: 3000,
      timeoutMsg: 'Escape did not close the React editor Find panel',
    });
    expect(await browser.$('[data-testid="sql-editor-content"]').isFocused()).toBe(true);
    await browser.setWindowSize(960, 720);
  });

  it('indents the selected lines with Meta+] and supports undo and redo', async () => {
    const original = 'SELECT 1;\nSELECT 2;\nSELECT 3';
    const indented = '  SELECT 1;\n  SELECT 2;\n  SELECT 3';
    const dbBefore = fs.readFileSync(dbPath);
    const readDocument = () =>
      browser.execute(() => {
        const content = document.querySelector('[data-testid="sql-editor-content"]');
        const host = content?.closest('.cm-editor') as
          | (HTMLElement & {
              cmView?: { view?: { state?: { doc?: { toString(): string } } } };
            })
          | null;
        return host?.cmView?.view?.state?.doc?.toString() ?? null;
      });

    await setEditorContent(original);
    await browser.keys(['Meta', 'a']);
    await browser.keys(['Meta', ']']);
    await browser.waitUntil(async () => (await readDocument()) === indented, {
      timeout: 3000,
      timeoutMsg: 'Meta+] did not indent every selected line by two spaces',
    });

    await browser.keys(['Meta', 'z']);
    await browser.waitUntil(async () => (await readDocument()) === original, {
      timeout: 3000,
      timeoutMsg: 'Meta+Z did not undo the line indentation',
    });

    await browser.keys(['Meta', 'Shift', 'Z']);
    await browser.waitUntil(async () => (await readDocument()) === indented, {
      timeout: 3000,
      timeoutMsg: 'Meta+Shift+Z did not redo the line indentation',
    });
    expect(fs.readFileSync(dbPath)).toEqual(dbBefore);
  });

  it('tracks IME composition on the mounted React editor without running SQL', async () => {
    await setEditorContent(query);
    const dbBefore = fs.readFileSync(dbPath);
    const composition = await browser.execute(() => {
      const host = document
        .querySelector('[data-testid="sql-editor-content"]')
        ?.closest('.cm-editor') as
        | (HTMLElement & {
            cmView?: {
              view?: {
                state?: { doc?: { toString(): string } };
                composing?: boolean;
                compositionStarted?: boolean;
              };
            };
          })
        | null;
      const view = host?.cmView?.view;
      const content = host?.querySelector<HTMLElement>('.cm-content');
      if (!view || !content) return null;

      content.focus();
      const before = view.state?.doc?.toString() ?? null;
      content.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true, data: '' }));
      const started = { active: view.composing, started: view.compositionStarted };
      content.dispatchEvent(
        new CompositionEvent('compositionupdate', {
          bubbles: true,
          data: 'zhongwen',
        }),
      );
      const updating = { active: view.composing, started: view.compositionStarted };
      content.dispatchEvent(
        new CompositionEvent('compositionend', { bubbles: true, data: '中文' }),
      );
      return {
        before,
        after: view.state?.doc?.toString() ?? null,
        started,
        updating,
        ended: { active: view.composing, started: view.compositionStarted },
      };
    });

    expect(composition).not.toBeNull();
    expect(composition?.before).toBe(query);
    expect(composition?.after).toBe(query);
    expect(composition?.started).toEqual({ active: false, started: true });
    expect(composition?.updating).toEqual({ active: false, started: true });
    expect(composition?.ended).toEqual({ active: false, started: false });
    expect(fs.readFileSync(dbPath)).toEqual(dbBefore);
    // WebKit may deliver the final IME confirmation key immediately after compositionend.
    // Let its 100ms composition guard expire before the next independent keyboard journey.
    await browser.pause(150);
  });

  it('wraps the same SQL at wide and narrow widths without losing toolbar actions', async () => {
    const originalSize = await browser.getWindowSize();
    const selected = "SELECT 'wrap-selected' AS value";
    const sql = `SELECT '${'ab e\u0301 界 '.repeat(65)}' AS value UNION ALL\n${selected}`;
    const readMetrics = () =>
      browser.execute(() => {
        const content = document.querySelector('[data-testid="sql-editor-content"]');
        const editor = content?.closest('.cm-editor') as HTMLElement | null;
        const scroller = editor?.querySelector<HTMLElement>('.cm-scroller');
        const firstLine = editor?.querySelector<HTMLElement>('.cm-line');
        const toolbar = document.querySelector<HTMLElement>('[data-testid="query-editor-toolbar"]');
        const lastAction = toolbar?.querySelector<HTMLElement>(
          '[data-testid="editor-favorites-toggle"]',
        );
        const view = editor as
          | (HTMLElement & {
              cmView?: { view?: { state?: { doc?: { toString(): string } } } };
            })
          | null;
        if (!editor || !scroller || !firstLine || !toolbar || !lastAction) return null;
        const toolbarRect = toolbar.getBoundingClientRect();
        const scrollLeft = toolbar.scrollLeft;
        toolbar.scrollLeft = toolbar.scrollWidth;
        const lastActionRect = lastAction.getBoundingClientRect();
        const lastActionReachable =
          lastActionRect.left >= toolbarRect.left - 1 &&
          lastActionRect.right <= toolbarRect.right + 1;
        toolbar.scrollLeft = scrollLeft;
        const lineHeight = Number.parseFloat(getComputedStyle(editor).lineHeight);
        return {
          viewport: { width: window.innerWidth, height: window.innerHeight },
          document: view?.cmView?.view?.state?.doc?.toString() ?? null,
          firstVisualLineHeight: firstLine.getBoundingClientRect().height,
          lineHeight,
          editorClientWidth: scroller.clientWidth,
          editorScrollWidth: scroller.scrollWidth,
          toolbarClientWidth: toolbar.clientWidth,
          toolbarScrollWidth: toolbar.scrollWidth,
          toolbarOverflowX: getComputedStyle(toolbar).overflowX,
          lastActionReachable,
        };
      });

    try {
      await setEditorContent(sql);
      const wide = await readMetrics();
      expect(wide).not.toBeNull();
      expect(wide?.viewport).toEqual({ width: 960, height: 720 });
      expect(wide?.document).toBe(sql);
      expect(wide?.firstVisualLineHeight).toBeGreaterThan((wide?.lineHeight ?? 0) * 2);
      expect(wide?.editorScrollWidth).toBeLessThanOrEqual((wide?.editorClientWidth ?? 0) + 1);

      await browser.setWindowSize(760, 640);
      await browser.waitUntil(
        async () => {
          const metrics = await readMetrics();
          return Boolean(metrics && metrics.viewport.width <= 760);
        },
        {
          timeout: 5000,
          timeoutMsg: 'React/Tauri window did not reach the narrow query viewport',
        },
      );
      await browser.waitUntil(
        async () => {
          const metrics = await readMetrics();
          return Boolean(
            metrics &&
              metrics.firstVisualLineHeight > (wide?.firstVisualLineHeight ?? 0) &&
              metrics.editorScrollWidth <= metrics.editorClientWidth + 1,
          );
        },
        {
          timeout: 5000,
          timeoutMsg: 'CodeMirror did not finish narrow-window wrapping before measurement',
        },
      );
      const narrow = await readMetrics();
      expect(narrow?.document).toBe(sql);
      expect(narrow?.firstVisualLineHeight).toBeGreaterThan(wide?.firstVisualLineHeight ?? 0);
      expect(narrow?.editorScrollWidth).toBeLessThanOrEqual((narrow?.editorClientWidth ?? 0) + 1);
      expect(
        narrow &&
          (narrow.toolbarScrollWidth <= narrow.toolbarClientWidth ||
            (['auto', 'scroll'].includes(narrow.toolbarOverflowX) && narrow.lastActionReachable)),
      ).toBe(true);
      if (screenshotDirectory) {
        await browser.saveScreenshot(
          path.join(screenshotDirectory, `react-query-editor-${THEME_MODE}-760x640.png`),
        );
      }
      console.log(
        `QUERY.wrap React/Tauri ${THEME_MODE} wide/narrow ${JSON.stringify({ wide, narrow })}`,
      );
    } finally {
      await browser.setWindowSize(originalSize.width, originalSize.height);
    }
  });

  it('ArrowDown advances to a wrapped visual row without editing the SQL', async () => {
    const sql = `SELECT '${'abcdefghij'.repeat(45)}';`;
    await setEditorContent(sql);

    const readEditor = (placeCaretAtStart: boolean) =>
      browser.execute((moveToStart: boolean) => {
        const content = document.querySelector('[data-testid="sql-editor-content"]');
        const editor = content?.closest('.cm-editor') as
          | (HTMLElement & {
              cmView?: {
                view?: {
                  state?: {
                    doc?: { toString(): string };
                    selection?: { main?: { from: number; to: number; head: number } };
                  };
                  dispatch?: (transaction: { selection: { anchor: number; head: number } }) => void;
                  focus?: () => void;
                  coordsAtPos?: (position: number) => { top: number } | null;
                };
              };
            })
          | null;
        const view = editor?.cmView?.view;
        const firstLine = editor?.querySelector<HTMLElement>('.cm-line');
        if (!editor || !view || !view.state?.doc || !firstLine || !view.dispatch) return null;
        if (moveToStart) {
          view.dispatch({ selection: { anchor: 0, head: 0 } });
          view.focus?.();
        }
        const state = view.state;
        const main = state.selection?.main;
        if (!state.doc || !main) return null;
        const caret = view.coordsAtPos?.(main.head);
        return {
          document: state.doc.toString(),
          from: main.from,
          to: main.to,
          head: main.head,
          caretTop: caret?.top ?? null,
          firstVisualLineHeight: firstLine.getBoundingClientRect().height,
          lineHeight: Number.parseFloat(getComputedStyle(editor).lineHeight),
        };
      }, placeCaretAtStart);

    const before = await readEditor(true);
    expect(before).not.toBeNull();
    expect(before?.document).toBe(sql);
    expect(before?.head).toBe(0);
    expect(before?.firstVisualLineHeight).toBeGreaterThan((before?.lineHeight ?? 0) * 2);

    // W3C WebDriver's defined key value for ArrowDown. This avoids treating
    // the platform spelling as literal text in WebKit's native input route.
    await browser.keys('\uE015');
    await browser.pause(100);
    const after = await readEditor(false);
    console.log(`QUERY.wrap React/Tauri ArrowDown caret ${JSON.stringify({ before, after })}`);
    expect(after?.document).toBe(sql);
    expect(after?.from).toBe(after?.head);
    expect(after?.to).toBe(after?.head);
    expect(after?.head).toBeGreaterThan(0);
    expect(after?.head).toBeLessThan(sql.length);
    expect(after?.caretTop).toBeGreaterThan(before?.caretTop ?? 0);
  });

  it('opens and cancels the Favorite form from Save without changing the query', async () => {
    await setEditorContent(query);
    const dbBefore = fs.readFileSync(dbPath);
    const readDocument = () =>
      browser.execute(() => {
        const content = document.querySelector('[data-testid="sql-editor-content"]');
        const host = content?.closest('.cm-editor') as
          | (HTMLElement & {
              cmView?: { view?: { state?: { doc?: { toString(): string } } } };
            })
          | null;
        return host?.cmView?.view?.state?.doc?.toString() ?? null;
      });

    await browser.$('[data-testid="editor-save-button"]').click();
    const dialog = browser.$('[role="dialog"]');
    await dialog.waitForDisplayed({ timeout: 3000 });
    expect((await dialog.getText()).replace(/\s+/g, ' ')).toContain(query.replace(/\s+/g, ' '));
    expect(await readDocument()).toBe(query);
    await browser.keys(['Escape']);
    await dialog.waitForDisplayed({ reverse: true, timeout: 3000 });
    expect(await readDocument()).toBe(query);
    expect(await browser.$('[data-testid="editor-save-button"]').isFocused()).toBe(true);
    expect(fs.readFileSync(dbPath)).toEqual(dbBefore);
  });

  it('opens and closes the unconfigured NL-to-SQL panel in the editor column', async () => {
    await setEditorContent(query);
    const toggle = await browser.$('[data-testid="editor-nl2sql-button"]');
    await toggle.click();
    const readMetrics = () =>
      browser.execute(() => {
        const rect = (element: Element | null | undefined): number[] | null => {
          if (!element) return null;
          const { x, y, width, height } = element.getBoundingClientRect();
          return [x, y, width, height].map((value) => Math.round(value * 100) / 100);
        };
        const message = Array.from(document.querySelectorAll('span')).find(
          (element) =>
            element.textContent?.trim() === 'Please configure an AI provider in Settings first',
        );
        const panel = message?.parentElement;
        const settings = Array.from(panel?.querySelectorAll('button') ?? []).find((element) =>
          element.textContent?.includes('Go to Settings'),
        );
        const editor = document.querySelector('[data-testid="sql-editor"]');
        const view = editor as
          | (HTMLElement & {
              cmView?: { view?: { state?: { doc?: { toString(): string } } } };
            })
          | null;
        return {
          viewport: { width: window.innerWidth, height: window.innerHeight },
          toolbar: rect(document.querySelector('[data-testid="query-editor-toolbar"]')),
          panel: rect(panel),
          message: rect(message),
          settings: rect(settings),
          editor: rect(editor),
          document: view?.cmView?.view?.state?.doc?.toString() ?? null,
        };
      });
    await browser.waitUntil(async () => (await readMetrics()).panel !== null, {
      timeout: 5000,
      timeoutMsg: 'The unconfigured NL-to-SQL panel did not open',
    });
    const metrics = await readMetrics();
    expect(metrics.viewport).toEqual({ width: 960, height: 720 });
    expect(metrics.document).toBe(query);
    expect(metrics.panel).not.toBeNull();
    expect(metrics.message).not.toBeNull();
    expect(metrics.settings).not.toBeNull();
    expect(metrics.editor).not.toBeNull();
    if (screenshotDirectory) {
      fs.mkdirSync(screenshotDirectory, { recursive: true });
      await browser.saveScreenshot(
        path.join(
          screenshotDirectory,
          `react-query-editor-nl2sql-unconfigured-${THEME_MODE}-960x720.png`,
        ),
      );
      fs.writeFileSync(
        path.join(
          screenshotDirectory,
          `react-query-editor-nl2sql-unconfigured-${THEME_MODE}-960x720.json`,
        ),
        `${JSON.stringify({ ...metrics, themeMode: THEME_MODE }, null, 2)}\n`,
      );
    }

    await toggle.click();
    await browser.waitUntil(async () => (await readMetrics()).panel === null, {
      timeout: 3000,
      timeoutMsg: 'The unconfigured NL-to-SQL panel did not close',
    });
    expect(await toggle.isFocused()).toBe(true);
  });
});
