import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { browser, $, expect } from '@wdio/globals';
import {
  clickCardConnectButton,
  clickNavigatorRefresh,
  closeExtraWindows,
  connectBackend,
  executeQuery,
  invokeBackend,
  parseQueryRows,
  setSafeMode,
  waitForNewQueryButton,
  waitForTableInSidebar,
} from '../helpers.js';

const ADMIN_ID = 'e2e_r23_truncate_admin';
const ADMIN_NAME = 'E2E R23 Truncate Admin';
const READER_ID = 'e2e_r23_truncate_reader';
const READER_NAME = 'E2E R23 Truncate Reader';
const PREFIX = process.env.DATAZEN_R23_SUFFIX || '7557a1b34e';
const THEME = process.env.E2E_THEME_MODE || 'light';
if (!/^[a-z0-9]{1,16}$/.test(PREFIX)) throw new Error('Invalid R23 fixture suffix');
if (THEME !== 'light' && THEME !== 'dark') throw new Error(`Unsupported R23 theme: ${THEME}`);
const CANCEL_TABLE = `rune_truncate_cancel_${PREFIX}`;
const DENIED_TABLE = `rune_truncate_denied_${PREFIX}`;
const SUCCESS_TABLE = `rune_truncate_success_${PREFIX}`;
const NATIVE_MENU_ENTRIES = [
  'Open Table',
  'Open Structure',
  'Generate SQL',
  'New Query',
  'Copy Name',
  'Copy DDL',
  'Export Data',
  '|',
  'Truncate',
  'Drop',
];

interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
}

interface DialogMetrics {
  viewport: { width: number; height: number };
  dialog: Rect;
  title: Rect;
  message: Rect;
  footer: Rect;
  cancel: Rect;
  confirm: Rect;
}

interface MenuMetrics {
  viewport: { width: number; height: number };
  menu: Rect;
  truncateItem: Rect;
  trigger: Rect;
  cursor: { x: number; y: number };
  labels: string[];
  entries: string[];
}

const NATIVE_DIALOG: Omit<DialogMetrics, 'viewport'> = {
  dialog: { x: 94, y: 357, width: 512, height: 186 },
  title: { x: 114, y: 375.5, width: 60, height: 20 },
  message: { x: 146, y: 430, width: 440, height: 40 },
  footer: { x: 94, y: 486, width: 512, height: 57 },
  cancel: { x: 439.05, y: 498.5, width: 63.84, height: 32 },
  confirm: { x: 510.89, y: 498.5, width: 75.11, height: 32 },
};

function pgValue(name: string): string {
  const value = process.env[name];
  if (!value) throw new Error(`Missing isolated PostgreSQL setting ${name}`);
  return value;
}

function artifactPath(name: string): string | null {
  const dir = process.env.DATAZEN_R23_ARTIFACT_DIR;
  if (!dir) return null;
  fs.mkdirSync(dir, { recursive: true });
  return path.join(dir, name);
}

function saveArtifactJson(name: string, value: unknown): void {
  const file = artifactPath(name);
  if (file) fs.writeFileSync(file, `${JSON.stringify(value, null, 2)}\n`);
}

async function saveArtifactScreenshot(name: string): Promise<void> {
  const file = artifactPath(name);
  if (file) await browser.saveScreenshot(file);
}

function queryFixture(sql: string): string {
  return execFileSync(
    pgValue('DATAZEN_R23_PSQL'),
    [
      '-X',
      '-qAt',
      '-w',
      '-h',
      pgValue('DATAZEN_R23_PG_HOST'),
      '-p',
      pgValue('DATAZEN_R23_PG_PORT'),
      '-U',
      pgValue('DATAZEN_R23_PG_USER'),
      '-d',
      pgValue('DATAZEN_R23_PG_DATABASE'),
      '-v',
      'ON_ERROR_STOP=1',
    ],
    {
      encoding: 'utf8',
      input: sql,
      env: { ...process.env, PGPASSWORD: pgValue('DATAZEN_R23_PG_PASSWORD') },
      stdio: ['pipe', 'pipe', 'pipe'],
    },
  ).trim();
}

async function saveProfile(
  id: string,
  name: string,
  user: string,
  password: string,
): Promise<void> {
  await invokeBackend('save_connection', {
    config: {
      id,
      name,
      databaseType: 'postgresql',
      host: pgValue('DATAZEN_R23_PG_HOST'),
      port: Number(pgValue('DATAZEN_R23_PG_PORT')),
      username: user,
      password,
      database: pgValue('DATAZEN_R23_PG_DATABASE'),
      sslMode: 'disable',
      readOnly: false,
      connectionTimeout: 8,
      maxPoolSize: 4,
    },
  });
}

async function connectProfile(
  id: string,
  name: string,
  user: string,
  table: string,
): Promise<void> {
  expect(await clickCardConnectButton(name)).toBe(true);
  await browser.waitUntil(
    async () =>
      browser.execute((connectionName: string) => {
        const row = Array.from(document.querySelectorAll<HTMLElement>('[data-conn-item]')).find(
          (candidate) => candidate.getAttribute('data-conn-name') === connectionName,
        );
        return row?.classList.contains('bg-accent/10') ?? false;
      }, name),
    { timeout: 10000, timeoutMsg: `Connection ${name} was not selected` },
  );
  await waitForNewQueryButton(20000);
  await clickNavigatorRefresh();
  await waitForTableInSidebar(table);
  const session = await connectBackend(id);
  const rows = parseQueryRows(await executeQuery(session, 'SELECT current_user;'));
  expect(rows[0]?.[0]).toBe(user);
}

async function disconnectProfile(name: string, table: string): Promise<void> {
  const opened = await browser.execute((connectionName: string) => {
    const row = Array.from(document.querySelectorAll<HTMLElement>('[data-conn-item]')).find(
      (candidate) => candidate.getAttribute('data-conn-name') === connectionName,
    );
    if (!row) return false;
    const bounds = row.getBoundingClientRect();
    row.dispatchEvent(
      new MouseEvent('contextmenu', {
        bubbles: true,
        cancelable: true,
        button: 2,
        clientX: bounds.left + bounds.width / 2,
        clientY: bounds.top + bounds.height / 2,
      }),
    );
    return true;
  }, name);
  expect(opened).toBe(true);
  await $('[data-testid="web-context-item-disconnect"]').waitForDisplayed({ timeout: 8000 });
  await $('[data-testid="web-context-item-disconnect"]').click();
  await browser.waitUntil(
    async () =>
      browser.execute(
        (tableName: string) =>
          Array.from(
            document.querySelectorAll<HTMLElement>(
              '[data-testid="schema-tree-node"][data-tree-node="table"][data-item-name]',
            ),
          ).every((row) => row.getAttribute('data-item-name') !== tableName),
        table,
      ),
    { timeout: 10000, timeoutMsg: `Connection ${name} still exposes ${table} after disconnect` },
  );
}

async function openTruncateMenu(table: string): Promise<void> {
  const opened = await browser.execute((tableName: string) => {
    const row = Array.from(
      document.querySelectorAll<HTMLElement>(
        '[data-testid="schema-tree-node"][data-tree-node="table"][data-item-name]',
      ),
    ).find((candidate) => candidate.getAttribute('data-item-name') === tableName);
    if (!row) return false;
    row.focus();
    const bounds = row.getBoundingClientRect();
    row.dispatchEvent(
      new MouseEvent('contextmenu', {
        bubbles: true,
        cancelable: true,
        button: 2,
        clientX: bounds.left + bounds.width / 2,
        clientY: bounds.top + bounds.height / 2,
      }),
    );
    return true;
  }, table);
  expect(opened).toBe(true);
  await $('[data-testid="web-context-item-truncate"]').waitForDisplayed({ timeout: 8000 });
}

async function waitForTruncateDialog(): Promise<void> {
  await $('[role="dialog"][aria-label="Truncate"]').waitForDisplayed({ timeout: 8000 });
  await browser.waitUntil(
    () =>
      browser.execute(() => {
        const dialog = document.querySelector<HTMLElement>(
          '[role="dialog"][aria-label="Truncate"]',
        );
        return dialog?.contains(document.activeElement) ?? false;
      }),
    { timeout: 5000, timeoutMsg: 'Truncate confirmation did not receive keyboard focus' },
  );
}

async function captureMenuMetrics(): Promise<MenuMetrics> {
  return browser.execute((tableName: string) => {
    const rect = (element: Element | null): Rect => {
      if (!element) throw new Error('R23 context menu geometry element is missing');
      const box = element.getBoundingClientRect();
      return {
        x: Math.round(box.x * 100) / 100,
        y: Math.round(box.y * 100) / 100,
        width: Math.round(box.width * 100) / 100,
        height: Math.round(box.height * 100) / 100,
      };
    };
    const menu = document.querySelector<HTMLElement>('[data-testid="web-context-menu"]');
    const menuItem = document.querySelector<HTMLElement>(
      '[data-testid="web-context-item-truncate"]',
    );
    const trigger = Array.from(
      document.querySelectorAll<HTMLElement>(
        '[data-testid="schema-tree-node"][data-tree-node="table"][data-item-name]',
      ),
    ).find((candidate) => candidate.getAttribute('data-item-name') === tableName);
    if (!menu || !menuItem || !trigger) throw new Error('R23 context menu or trigger is missing');
    const triggerRect = rect(trigger);
    const entries = Array.from(
      menu.querySelectorAll<HTMLElement>('[role="menuitem"], [role="separator"]'),
    ).map((item) =>
      item.getAttribute('role') === 'separator'
        ? '|'
        : (item.textContent ?? '').replace(/\s+/g, ' ').trim(),
    );
    return {
      viewport: { width: window.innerWidth, height: window.innerHeight },
      menu: rect(menu),
      truncateItem: rect(menuItem),
      trigger: triggerRect,
      cursor: {
        x: triggerRect.x + triggerRect.width / 2,
        y: triggerRect.y + triggerRect.height / 2,
      },
      labels: Array.from(menu.querySelectorAll<HTMLElement>('[role="menuitem"]')).map((item) =>
        (item.textContent ?? '').replace(/\s+/g, ' ').trim(),
      ),
      entries,
    };
  }, CANCEL_TABLE);
}

function expectMenuAnchored(menu: MenuMetrics): void {
  const pad = 8;
  let x = menu.cursor.x;
  let y = menu.cursor.y;
  if (x + menu.menu.width > menu.viewport.width - pad) x -= menu.menu.width;
  x = Math.min(Math.max(x, pad), menu.viewport.width - pad - menu.menu.width);
  if (y + menu.menu.height > menu.viewport.height - pad) y -= menu.menu.height;
  y = Math.min(Math.max(y, pad), menu.viewport.height - pad - menu.menu.height);
  expect(Math.abs(menu.menu.x - x)).toBeLessThanOrEqual(1);
  expect(Math.abs(menu.menu.y - y)).toBeLessThanOrEqual(1);
  expect(menu.menu.x).toBeGreaterThanOrEqual(pad);
  expect(menu.menu.y).toBeGreaterThanOrEqual(pad);
  expect(menu.menu.x + menu.menu.width).toBeLessThanOrEqual(menu.viewport.width - pad + 1);
  expect(menu.menu.y + menu.menu.height).toBeLessThanOrEqual(menu.viewport.height - pad + 1);
}

async function captureDialogMetrics(): Promise<DialogMetrics> {
  return browser.execute((tableName: string) => {
    const rect = (element: Element | null): Rect => {
      if (!element) throw new Error('R23 dialog geometry element is missing');
      const box = element.getBoundingClientRect();
      return {
        x: Math.round(box.x * 100) / 100,
        y: Math.round(box.y * 100) / 100,
        width: Math.round(box.width * 100) / 100,
        height: Math.round(box.height * 100) / 100,
      };
    };
    const dialog = document.querySelector<HTMLElement>('[role="dialog"][aria-label="Truncate"]');
    if (!dialog) throw new Error('R23 dialog is missing');
    const titleId = dialog.getAttribute('aria-labelledby');
    const title = titleId ? document.getElementById(titleId) : null;
    const message = Array.from(dialog.querySelectorAll<HTMLElement>('p')).find((node) =>
      node.textContent?.includes(`"${tableName}"`),
    );
    const footer = Array.from(dialog.children).find((child) =>
      child.querySelector('[data-testid="confirm-dialog-cancel"]'),
    );
    const cancel = dialog.querySelector<HTMLElement>('[data-testid="confirm-dialog-cancel"]');
    const confirm = dialog.querySelector<HTMLElement>('[data-testid="confirm-dialog-ok"]');
    return {
      viewport: { width: window.innerWidth, height: window.innerHeight },
      dialog: rect(dialog),
      title: rect(title),
      message: rect(message ?? null),
      footer: rect(footer ?? null),
      cancel: rect(cancel),
      confirm: rect(confirm),
    };
  }, CANCEL_TABLE);
}

function expectRectNear(actual: Rect, expected: Rect, label: string, tolerance = 8): void {
  for (const key of ['x', 'y', 'width', 'height'] as const) {
    const difference = Math.abs(actual[key] - expected[key]);
    if (difference > tolerance) {
      throw new Error(`${label}.${key} differs from Native by ${difference}px`);
    }
  }
}

async function cancelWithEscape(): Promise<{
  rowFocused: boolean;
  tagName: string;
  testId: string | null;
  itemName: string | null;
}> {
  await browser.keys('Escape');
  await browser.waitUntil(
    async () => !(await $('[role="dialog"][aria-label="Truncate"]').isExisting()),
    { timeout: 5000, timeoutMsg: 'Escape did not close the truncate confirmation' },
  );
  try {
    await browser.waitUntil(
      async () =>
        browser.execute(
          (tableName: string) =>
            document.activeElement?.matches(
              `[data-testid="schema-tree-node"][data-tree-node="table"][data-item-name="${tableName}"]`,
            ) ?? false,
          CANCEL_TABLE,
        ),
      { timeout: 5000, timeoutMsg: 'Escape closed the dialog without restoring table-row focus' },
    );
  } catch {
    const diagnostic = await browser.execute((tableName: string) => {
      const active = document.activeElement as HTMLElement | null;
      const row = Array.from(
        document.querySelectorAll<HTMLElement>('[data-testid="schema-tree-node"]'),
      ).find((candidate) => candidate.getAttribute('data-item-name') === tableName);
      return {
        activeTag: active?.tagName ?? null,
        activeTestId: active?.getAttribute('data-testid') ?? null,
        activeItemName: active?.getAttribute('data-item-name') ?? null,
        rowConnected: row?.isConnected ?? false,
        rowTabIndex: row?.tabIndex ?? null,
      };
    }, CANCEL_TABLE);
    throw new Error(`Escape did not restore table-row focus: ${JSON.stringify(diagnostic)}`);
  }
  return browser.execute((tableName: string) => {
    const active = document.activeElement as HTMLElement | null;
    return {
      rowFocused:
        active?.matches(
          `[data-testid="schema-tree-node"][data-tree-node="table"][data-item-name="${tableName}"]`,
        ) ?? false,
      tagName: active?.tagName ?? '',
      testId: active?.getAttribute('data-testid') ?? null,
      itemName: active?.getAttribute('data-item-name') ?? null,
    };
  }, CANCEL_TABLE);
}

describe(`R23 ${THEME} React/Tauri truncate dialog parity`, () => {
  let mainWindow: string | undefined;

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    const settings = await invokeBackend<Record<string, unknown>>('get_host_settings');
    const theme =
      typeof settings.theme === 'object' && settings.theme !== null
        ? (settings.theme as Record<string, unknown>)
        : {};
    await invokeBackend('save_host_settings', {
      settings: {
        ...settings,
        language: 'en',
        safeMode: false,
        theme: { ...theme, mode: THEME, packId: null },
      },
    });
    await invokeBackend('delete_connection', { id: ADMIN_ID }).catch(() => {});
    await invokeBackend('delete_connection', { id: READER_ID }).catch(() => {});
    await saveProfile(
      ADMIN_ID,
      ADMIN_NAME,
      pgValue('DATAZEN_R23_PG_USER'),
      pgValue('DATAZEN_R23_PG_PASSWORD'),
    );
    await saveProfile(
      READER_ID,
      READER_NAME,
      pgValue('DATAZEN_R23_PG_READER'),
      pgValue('DATAZEN_R23_PG_READER_PASSWORD'),
    );
    await browser.execute(() => location.reload());
    await $('[data-testid="workspace-nav-databases"]').waitForDisplayed({ timeout: 15000 });
    await setSafeMode(false);
    await connectProfile(ADMIN_ID, ADMIN_NAME, pgValue('DATAZEN_R23_PG_USER'), CANCEL_TABLE);
  });

  after(async () => {
    if (mainWindow) {
      await closeExtraWindows(mainWindow).catch(() => {});
      await browser.switchToWindow(mainWindow).catch(() => {});
      await invokeBackend('delete_connection', { id: ADMIN_ID }).catch(() => {});
      await invokeBackend('delete_connection', { id: READER_ID }).catch(() => {});
    }
  });

  it('matches the Native 700x900 menu and dialog, cancels without writes, and restores row focus', async () => {
    expect(await browser.execute(() => ({ width: innerWidth, height: innerHeight }))).toEqual({
      width: 700,
      height: 900,
    });
    expect(queryFixture(`SELECT count(*)::int FROM public."${CANCEL_TABLE}";`)).toBe('2');
    await openTruncateMenu(CANCEL_TABLE);
    const menu = await captureMenuMetrics();
    expect(menu.viewport).toEqual({ width: 700, height: 900 });
    expect(menu.entries).toEqual(NATIVE_MENU_ENTRIES);
    expect(menu.labels.every((label) => label.length > 0)).toBe(true);
    expect(menu.menu.width).toBe(160);
    expect(menu.menu.height).toBe(261);
    expect(menu.truncateItem.height).toBe(28);
    expectMenuAnchored(menu);
    saveArtifactJson(`react-truncate-menu-${THEME}-700x900.json`, menu);
    await saveArtifactScreenshot(`react-truncate-menu-${THEME}-700x900.png`);
    const item = await $('[data-testid="web-context-item-truncate"]');
    await item.click();
    await waitForTruncateDialog();

    const metrics = await captureDialogMetrics();
    console.log(`[r23-react-tauri] menu geometry ${JSON.stringify(menu)}`);
    console.log(`[r23-react-tauri] dialog geometry ${JSON.stringify(metrics)}`);
    saveArtifactJson(`react-truncate-dialog-${THEME}-700x900.json`, metrics);
    await saveArtifactScreenshot(`react-truncate-dialog-${THEME}-700x900.png`);
    expect(metrics.viewport).toEqual({ width: 700, height: 900 });
    expectRectNear(metrics.dialog, NATIVE_DIALOG.dialog, 'dialog');
    expectRectNear(metrics.title, NATIVE_DIALOG.title, 'title');
    expectRectNear(metrics.message, NATIVE_DIALOG.message, 'message');
    expectRectNear(metrics.footer, NATIVE_DIALOG.footer, 'footer');
    expectRectNear(metrics.cancel, NATIVE_DIALOG.cancel, 'cancel button');
    expectRectNear(metrics.confirm, NATIVE_DIALOG.confirm, 'confirm button');

    const focus = await cancelWithEscape();
    console.log(`[r23-react-tauri] focus after Escape ${JSON.stringify(focus)}`);
    expect(focus.rowFocused).toBe(true);
    expect(queryFixture(`SELECT count(*)::int FROM public."${CANCEL_TABLE}";`)).toBe('2');
  });

  it('shows a database permission failure and leaves denied rows intact', async () => {
    await connectProfile(READER_ID, READER_NAME, pgValue('DATAZEN_R23_PG_READER'), DENIED_TABLE);
    await openTruncateMenu(DENIED_TABLE);
    await $('[data-testid="web-context-item-truncate"]').click();
    await waitForTruncateDialog();
    await $('[data-testid="confirm-dialog-ok"]').click();
    await browser.waitUntil(
      async () => (await $('body').getText()).toLowerCase().includes('permission denied'),
      { timeout: 8000, timeoutMsg: 'PostgreSQL permission failure was not shown in the UI' },
    );
    expect(queryFixture(`SELECT count(*)::int FROM public."${DENIED_TABLE}";`)).toBe('2');
  });

  it('submits a real truncate and keeps the table object', async () => {
    await disconnectProfile(READER_NAME, DENIED_TABLE);
    await connectProfile(ADMIN_ID, ADMIN_NAME, pgValue('DATAZEN_R23_PG_USER'), SUCCESS_TABLE);
    await openTruncateMenu(SUCCESS_TABLE);
    await $('[data-testid="web-context-item-truncate"]').click();
    await waitForTruncateDialog();
    await $('[data-testid="confirm-dialog-ok"]').click();
    await browser.waitUntil(
      async () => queryFixture(`SELECT count(*)::int FROM public."${SUCCESS_TABLE}";`) === '0',
      { timeout: 10000, timeoutMsg: 'PostgreSQL truncate did not clear the table rows' },
    );
    expect(
      queryFixture(
        `SELECT count(*)::int FROM information_schema.tables WHERE table_schema='public' AND table_name='${SUCCESS_TABLE}';`,
      ),
    ).toBe('1');
  });
});
