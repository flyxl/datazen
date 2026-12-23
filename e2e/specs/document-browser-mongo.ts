import fs from 'node:fs';
import path from 'node:path';
import { browser, $, expect } from '@wdio/globals';
import {
  clickNavigatorRefresh,
  clickTableInSidebar,
  closeExtraWindows,
  dblclickConnByExactName,
  expandConnectedConnectionInNavigator,
  findCardByName,
  invokeBackend,
  openConnectionsWorkspace,
} from '../helpers.js';

const READ_ONLY_ID = 'e2e_mongo_document_readonly';
const READ_WRITE_ID = 'e2e_mongo_document_readwrite';
const READ_ONLY_NAME = 'Rune MongoDB Documents Read Only';
const READ_WRITE_NAME = 'Rune MongoDB Documents Read Write';
const MONGO_PORT = Number(process.env.DATAZEN_MONGO_PORT ?? 0);
const THEME_MODE = process.env.DATAZEN_E2E_THEME_MODE === 'dark' ? 'dark' : 'light';
const run = MONGO_PORT > 0 ? describe : describe.skip;

function mongoConnection(id: string, name: string, readOnly: boolean) {
  return {
    id,
    name,
    databaseType: 'mongodb',
    host: '127.0.0.1',
    port: MONGO_PORT,
    username: '',
    password: '',
    database: 'rune_docs_a',
    readOnly,
    connectionTimeout: 6,
    maxPoolSize: 3,
  };
}

async function exactButtonCount(label: string): Promise<number> {
  return browser.execute(
    (wanted: string) =>
      Array.from(document.querySelectorAll('button')).filter(
        (button) => (button.textContent ?? '').replace(/\s+/g, ' ').trim() === wanted,
      ).length,
    label,
  );
}

async function documentSidebarButtonCount(label: string): Promise<number> {
  return browser.execute((wanted: string) => {
    const sidebar = Array.from(document.querySelectorAll('aside.w-56')).find(
      (aside) =>
        (aside.textContent ?? '').includes('Databases') &&
        (aside.textContent ?? '').includes('Collections'),
    );
    if (!sidebar) return 0;
    return Array.from(sidebar.querySelectorAll('button')).filter(
      (button) => (button.textContent ?? '').replace(/\s+/g, ' ').trim() === wanted,
    ).length;
  }, label);
}

async function clickDocumentSidebarButton(label: string): Promise<void> {
  const clicked = await browser.execute((wanted: string) => {
    const sidebar = Array.from(document.querySelectorAll('aside.w-56')).find(
      (aside) =>
        (aside.textContent ?? '').includes('Databases') &&
        (aside.textContent ?? '').includes('Collections'),
    );
    const target = Array.from(sidebar?.querySelectorAll('button') ?? []).find(
      (button) => (button.textContent ?? '').replace(/\s+/g, ' ').trim() === wanted,
    );
    if (!target) return false;
    target.click();
    return true;
  }, label);
  if (!clicked) {
    const sidebarState = await browser.execute(() =>
      Array.from(document.querySelectorAll('aside')).map((aside) => ({
        className: aside.className,
        text: (aside.textContent ?? '').replace(/\s+/g, ' ').trim().slice(0, 500),
        buttons: Array.from(aside.querySelectorAll('button')).map((button) =>
          (button.textContent ?? '').replace(/\s+/g, ' ').trim(),
        ),
      })),
    );
    console.log(`Mongo document sidebars ${JSON.stringify(sidebarState)}`);
  }
  expect(clicked).toBe(true);
}

async function openMongoCollectionFromNavigator(
  database: string,
  collection: string,
): Promise<void> {
  const expand = async (kind: 'db' | 'schema' | 'category') =>
    browser.execute(
      (db: string, nodeKind: string) => {
        const rows = Array.from(
          document.querySelectorAll<HTMLElement>('[data-testid="schema-tree-node"]'),
        );
        const row = rows.find((candidate) => {
          if (candidate.dataset.treeNode !== nodeKind) return false;
          if (nodeKind === 'db') return candidate.dataset.dbName === db;
          if (nodeKind === 'schema') return candidate.textContent?.trim() === db;
          return candidate.dataset.catId === 'tables';
        });
        if (!row) return false;
        if (row.getAttribute('aria-expanded') !== 'true') row.click();
        return true;
      },
      database,
      kind,
    );

  await browser.waitUntil(() => expand('db'), {
    timeout: 15000,
    timeoutMsg: `MongoDB database node did not appear: ${database}`,
  });
  await browser.waitUntil(() => expand('schema'), {
    timeout: 15000,
    timeoutMsg: `MongoDB namespace node did not appear: ${database}`,
  });
  await browser.waitUntil(() => expand('category'), {
    timeout: 15000,
    timeoutMsg: `MongoDB collections category did not appear: ${database}`,
  });
  await browser.waitUntil(
    async () =>
      browser.execute(
        (name: string) =>
          Array.from(
            document.querySelectorAll<HTMLElement>(
              '[data-testid="schema-tree-node"][data-tree-node="table"]',
            ),
          ).some((row) => row.dataset.itemName === name),
        collection,
      ),
    { timeout: 15000, timeoutMsg: `MongoDB collection node did not appear: ${collection}` },
  );
  const collectionRow = await $(
    `[data-testid="schema-tree-node"][data-tree-node="table"][data-item-name="${collection}"]`,
  );
  await collectionRow.waitForClickable({ timeout: 5000 });
  await collectionRow.click();
  await browser.waitUntil(
    async () => (await $('body').getText()).includes(`${database}.${collection}`),
    {
      timeout: 15000,
      timeoutMsg: `MongoDB document workbench did not open ${database}.${collection}`,
    },
  );
}

async function clickButtonContaining(text: string): Promise<void> {
  const clicked = await browser.execute((needle: string) => {
    const target = Array.from(document.querySelectorAll('button')).find((button) =>
      (button.textContent ?? '').includes(needle),
    );
    if (!target) return false;
    target.click();
    return true;
  }, text);
  expect(clicked).toBe(true);
}

async function clickDocumentTab(label: 'Documents' | 'Queries'): Promise<void> {
  const clicked = await browser.execute((name: string) => {
    const button = Array.from(document.querySelectorAll('button')).find(
      (candidate) =>
        (candidate.textContent ?? '').trim() === name && candidate.className.includes('px-4 py-3'),
    );
    if (!button) return false;
    button.click();
    return true;
  }, label);
  expect(clicked).toBe(true);
  await browser.waitUntil(
    async () =>
      browser.execute((name: string) => {
        const button = Array.from(document.querySelectorAll('button')).find(
          (candidate) =>
            (candidate.textContent ?? '').trim() === name &&
            candidate.className.includes('px-4 py-3'),
        );
        return button?.className.includes('font-medium') === true;
      }, label),
    { timeout: 5000, timeoutMsg: `MongoDB document tab did not activate: ${label}` },
  );
  if (label === 'Documents') {
    await browser.waitUntil(
      async () =>
        browser.execute(() =>
          Array.from(document.querySelectorAll('aside.w-56')).some(
            (aside) =>
              (aside.textContent ?? '').includes('Databases') &&
              (aside.textContent ?? '').includes('Collections'),
          ),
        ),
      { timeout: 5000, timeoutMsg: 'MongoDB document collections sidebar did not return' },
    );
  }
}

async function setDocumentQuery(sql: string): Promise<void> {
  const updated = await browser.execute((value: string) => {
    const hint = Array.from(document.querySelectorAll('span')).find(
      (span) => span.textContent?.trim() === '⌘+Enter — Queries',
    );
    const panel = hint?.parentElement?.parentElement;
    const editor = panel?.querySelector<HTMLElement>('[data-testid="sql-editor-content"]');
    const host = editor?.closest('.cm-editor') as
      | (HTMLElement & {
          cmView?: {
            view?: {
              state: { doc: { length: number; toString(): string } };
              dispatch: (transaction: unknown) => void;
            };
          };
        })
      | null
      | undefined;
    const view = host?.cmView?.view;
    if (!view) return false;
    view.dispatch({
      changes: { from: 0, to: view.state.doc.length, insert: value },
      selection: { anchor: value.length },
    });
    return true;
  }, sql);
  expect(updated).toBe(true);
  await browser.waitUntil(
    async () =>
      browser.execute((value: string) => {
        const hint = Array.from(document.querySelectorAll('span')).find(
          (span) => span.textContent?.trim() === '⌘+Enter — Queries',
        );
        const panel = hint?.parentElement?.parentElement;
        const editor = panel?.querySelector<HTMLElement>('[data-testid="sql-editor-content"]');
        const host = editor?.closest('.cm-editor') as
          | (HTMLElement & {
              cmView?: { view?: { state?: { doc?: { toString(): string } } } };
            })
          | null
          | undefined;
        return host?.cmView?.view?.state?.doc?.toString() === value;
      }, sql),
    { timeout: 5000, timeoutMsg: 'Document Queries editor did not accept the command' },
  );
}

async function documentQueryState(): Promise<{
  panelFound: boolean;
  text: string;
  error: string;
  headers: string[];
  rows: string[];
  editor: string;
}> {
  return browser.execute(() => {
    const hint = Array.from(document.querySelectorAll('span')).find(
      (span) => span.textContent?.trim() === '⌘+Enter — Queries',
    );
    const panel = hint?.parentElement?.parentElement;
    const editor = panel?.querySelector<HTMLElement>('[data-testid="sql-editor-content"]');
    const host = editor?.closest('.cm-editor') as
      | (HTMLElement & {
          cmView?: { view?: { state?: { doc?: { toString(): string } } } };
        })
      | null
      | undefined;
    const resultPanel = panel?.children[2];
    const grid = resultPanel?.querySelector('div.min-w-max');
    const headerRow = grid?.children[0];
    const dataRows = grid?.children[1];
    return {
      panelFound: panel !== undefined,
      text: panel?.textContent ?? '',
      error: panel?.querySelector('[data-testid="copyable-error-message"]')?.textContent ?? '',
      headers: Array.from(headerRow?.children ?? []).map((cell) => (cell.textContent ?? '').trim()),
      rows: Array.from(dataRows?.querySelectorAll('button') ?? []).map((row) =>
        (row.textContent ?? '').trim(),
      ),
      editor: host?.cmView?.view?.state?.doc?.toString() ?? '',
    };
  });
}

async function clickDocumentQueryExecute(): Promise<void> {
  const clicked = await browser.execute(() => {
    const hint = Array.from(document.querySelectorAll('span')).find(
      (span) => span.textContent?.trim() === '⌘+Enter — Queries',
    );
    const panel = hint?.parentElement?.parentElement;
    const button = Array.from(panel?.querySelectorAll('button') ?? []).find(
      (candidate) => (candidate.textContent ?? '').trim() === 'Execute',
    );
    if (!button) return false;
    button.click();
    return true;
  });
  expect(clicked).toBe(true);
}

async function clickMongoConnection(name: string): Promise<void> {
  expect(await findCardByName(name)).not.toBeNull();
  expect(await dblclickConnByExactName(name)).toBe(true);
  try {
    await expandConnectedConnectionInNavigator(name);
  } catch (error) {
    const visibleText = await browser.execute(() =>
      (document.body.innerText ?? '').replace(/\s+/g, ' ').slice(0, 1200),
    );
    console.log(`Mongo connection page after open: ${visibleText}`);
    throw error;
  }
  await clickNavigatorRefresh();
  await openMongoCollectionFromNavigator('rune_docs_a', 'browse_entry');
  await browser.waitUntil(
    async () => (await $('body').getText()).includes('rune_docs_a.browse_entry'),
    { timeout: 15000, timeoutMsg: 'MongoDB collection did not open in the document workbench' },
  );
}

async function setDocumentFilter(value: string): Promise<void> {
  const input = await $('input[placeholder*="status"]');
  await input.waitForDisplayed({ timeout: 5000 });
  await input.setValue(value);
  await clickButtonContaining('Apply filter');
}

async function captureDocumentLayout(
  viewport: { width: number; height: number },
  label: string,
): Promise<void> {
  await browser.setWindowSize(viewport.width, viewport.height);
  await browser.pause(250);
  const geometry = await browser.execute(() => {
    const rect = (element: Element | null) => {
      if (!element) return null;
      const box = element.getBoundingClientRect();
      return [box.x, box.y, box.width, box.height].map((value) => Math.round(value * 10) / 10);
    };
    const databaseSidebar = Array.from(document.querySelectorAll('aside')).find(
      (aside) =>
        (aside.textContent ?? '').includes('Databases') &&
        (aside.textContent ?? '').includes('Collections'),
    );
    const resultRow = Array.from(document.querySelectorAll('button')).find((button) =>
      (button.textContent ?? '').includes('first-db-paid'),
    );
    const tableViewport = resultRow?.closest('div[class*="overflow-auto"]') ?? null;
    const detail = Array.from(document.querySelectorAll('textarea')).find((textarea) =>
      textarea.hasAttribute('readonly'),
    );
    const heading = Array.from(document.querySelectorAll('span')).find(
      (span) => span.textContent?.trim() === 'rune_docs_a.orders',
    );
    return {
      viewport: { width: window.innerWidth, height: window.innerHeight },
      databaseSidebar: rect(databaseSidebar ?? null),
      collectionHeading: rect(heading ?? null),
      tableViewport: rect(tableViewport),
      detailEditor: rect(detail?.parentElement?.parentElement ?? null),
    };
  });
  console.log(`Mongo document React geometry ${label} ${JSON.stringify(geometry)}`);

  const artifactDir = process.env.DATAZEN_E2E_OBJECTS_ARTIFACT_DIR;
  if (artifactDir) {
    fs.mkdirSync(artifactDir, { recursive: true });
    await browser.saveScreenshot(path.join(artifactDir, `react-documents-${label}.png`));
  }
}

run(`MongoDB Documents workbench ${THEME_MODE} Native/Tauri journey`, () => {
  let mainWindow: string | undefined;

  before(async () => {
    if (MONGO_PORT <= 0)
      throw new Error('DATAZEN_MONGO_PORT must point to the isolated fixture server');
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
        theme: { ...theme, mode: THEME_MODE, packId: null },
      },
    });
    await invokeBackend('delete_connection', { id: READ_ONLY_ID }).catch(() => {});
    await invokeBackend('delete_connection', { id: READ_WRITE_ID }).catch(() => {});
    await invokeBackend('save_connection', {
      config: mongoConnection(READ_ONLY_ID, READ_ONLY_NAME, true),
    });
    await invokeBackend('save_connection', {
      config: mongoConnection(READ_WRITE_ID, READ_WRITE_NAME, false),
    });
    const saved = await invokeBackend<Array<Record<string, unknown>>>('get_connections');
    const probeConfig = saved.find((connection) => connection.id === READ_ONLY_ID);
    expect(probeConfig).toBeDefined();
    console.log(
      `Saved MongoDB connection projection ${JSON.stringify({
        id: probeConfig?.id,
        databaseType: probeConfig?.databaseType,
        host: probeConfig?.host,
        port: probeConfig?.port,
        database: probeConfig?.database,
        readOnly: probeConfig?.readOnly,
      })}`,
    );
    const probeSession = await invokeBackend<string>('connect', { connectionId: READ_ONLY_ID });
    await invokeBackend('disconnect', { dbSessionId: probeSession });
    await browser.execute(() => location.reload());
    await $('[data-testid="workspace-nav-databases"]').waitForDisplayed({ timeout: 15000 });
    await openConnectionsWorkspace(mainWindow);
    await clickMongoConnection(READ_ONLY_NAME);
  });

  after(async () => {
    if (!mainWindow) return;
    await closeExtraWindows(mainWindow).catch(() => {});
    await browser.switchToWindow(mainWindow).catch(() => {});
    // The shared E2E teardown closes owned workspace sessions before deleting
    // ephemeral connection profiles. Deleting these here first can make the
    // panel close path lose the connection context it needs for its receipt.
  });

  it('lists scoped collections, filters and opens detail read only, then honors writable mutations', async () => {
    const body = await $('body');
    await body.waitForDisplayed();
    expect(await body.getText()).toContain('rune_docs_a.browse_entry');
    expect(await documentSidebarButtonCount('orders')).toBe(1);
    expect(await documentSidebarButtonCount('customers')).toBe(1);

    await clickDocumentSidebarButton('orders');
    await browser.waitUntil(async () => (await body.getText()).includes('first-db-paid'), {
      timeout: 12000,
      timeoutMsg: 'The selected MongoDB collection did not load documents',
    });
    await setDocumentFilter('{"state":"paid"}');
    await browser.waitUntil(async () => (await body.getText()).includes('first-db-paid'), {
      timeout: 8000,
      timeoutMsg: 'The MongoDB filter did not retain its matching document',
    });
    expect(await body.getText()).not.toContain('first-db-unpaid');

    await setDocumentFilter('{"state":');
    await browser.waitUntil(
      async () =>
        browser.execute(() =>
          Array.from(document.querySelectorAll('[class*="bg-red-500"]')).some(
            (element) => (element.textContent ?? '').trim().length > 0,
          ),
        ),
      { timeout: 8000, timeoutMsg: 'Invalid MongoDB JSON filter was not reported' },
    );
    await setDocumentFilter('{}');
    await browser.waitUntil(async () => (await body.getText()).includes('first-db-unpaid'), {
      timeout: 8000,
      timeoutMsg: 'Clearing the MongoDB filter did not restore both documents',
    });

    await clickButtonContaining('first-db-paid');
    const readOnlyEditor = await $('textarea[readonly]');
    await readOnlyEditor.waitForDisplayed({ timeout: 5000 });
    expect(await exactButtonCount('Insert document')).toBe(0);
    expect(await exactButtonCount('Delete')).toBe(0);
    await captureDocumentLayout({ width: 960, height: 640 }, '960x640');
    await captureDocumentLayout({ width: 1440, height: 900 }, '1440x900');

    await clickDocumentTab('Queries');
    const aggregate = JSON.stringify(
      {
        database: 'rune_docs_a',
        collection: 'orders',
        pipeline: [{ $match: { state: 'unpaid' } }, { $count: 'unpaid_documents' }],
      },
      null,
      2,
    );
    await setDocumentQuery(aggregate);
    await clickDocumentQueryExecute();
    try {
      await browser.waitUntil(
        async () => {
          const state = await documentQueryState();
          return state.headers.includes('unpaid_documents') || state.error.length > 0;
        },
        {
          timeout: 15000,
          timeoutMsg: 'React/Tauri MongoDB query showed neither a result nor an error',
        },
      );
    } catch (error) {
      console.log(
        `React/Tauri MongoDB aggregate pending state ${JSON.stringify(await documentQueryState())}`,
      );
      throw error;
    }
    const aggregateState = await documentQueryState();
    console.log(`React/Tauri MongoDB aggregate result ${JSON.stringify(aggregateState)}`);
    expect(aggregateState.error).toBe('');
    expect(aggregateState.headers).toContain('unpaid_documents');
    expect(aggregateState.rows).toEqual(['1']);

    await clickDocumentTab('Documents');

    await clickDocumentSidebarButton('rune_docs_b');
    await browser.waitUntil(
      async () =>
        browser.execute(() => {
          const sidebar = document.querySelector('aside.w-56');
          if (!sidebar) return false;
          const labels = Array.from(sidebar.querySelectorAll('button')).map((button) =>
            (button.textContent ?? '').replace(/\s+/g, ' ').trim(),
          );
          return (
            labels.includes('orders') &&
            !labels.includes('browse_entry') &&
            !(sidebar.textContent ?? '').includes('Loading')
          );
        }),
      {
        timeout: 8000,
        timeoutMsg: 'Switching MongoDB databases did not update the workbench scope',
      },
    );
    await clickDocumentSidebarButton('orders');
    await browser.waitUntil(async () => (await body.getText()).includes('second-db-paid'), {
      timeout: 10000,
      timeoutMsg: 'The selected second database collection did not load',
    });
    expect(await body.getText()).not.toContain('first-db-paid');

    await openConnectionsWorkspace(mainWindow);
    await clickMongoConnection(READ_WRITE_NAME);
    await clickDocumentSidebarButton('orders');
    await browser.waitUntil(async () => (await body.getText()).includes('first-db-paid'), {
      timeout: 10000,
      timeoutMsg: 'Writable MongoDB collection did not load',
    });
    await clickButtonContaining('first-db-paid');
    const editor = await $('textarea');
    await editor.waitForDisplayed({ timeout: 5000 });
    expect(await exactButtonCount('Insert document')).toBeGreaterThan(0);
    await editor.setValue('{"_id":"wrong-id","title":"must-not-write"}');
    await clickButtonContaining('Save');
    await browser.waitUntil(
      async () => (await body.getText()).includes('The document ID cannot be changed.'),
      { timeout: 8000, timeoutMsg: 'Changing a MongoDB document _id was not refused' },
    );

    await editor.setValue('{"_id":"alpha","title":"updated-by-tauri","state":"paid"}');
    await clickButtonContaining('Save');
    await browser.waitUntil(
      async () =>
        browser.execute(() =>
          Array.from(document.querySelectorAll('button')).some((button) =>
            (button.textContent ?? '').includes('updated-by-tauri'),
          ),
        ),
      { timeout: 10000, timeoutMsg: 'Writable MongoDB document update did not refresh the result' },
    );

    await clickButtonContaining('updated-by-tauri');
    await clickButtonContaining('Delete');
    const dialog = await $('[role="dialog"]');
    await dialog.waitForDisplayed({ timeout: 5000 });
    await $('[data-testid="confirm-dialog-cancel"]').click();
    await browser.waitUntil(
      async () =>
        !(await $('[role="dialog"]')
          .isDisplayed()
          .catch(() => false)),
      {
        timeout: 5000,
        timeoutMsg: 'Cancelling MongoDB document delete did not close confirmation',
      },
    );
    expect(await body.getText()).toContain('updated-by-tauri');

    await clickButtonContaining('Delete');
    await $('[data-testid="confirm-dialog-ok"]').click();
    await browser.waitUntil(async () => !(await body.getText()).includes('updated-by-tauri'), {
      timeout: 10000,
      timeoutMsg: 'Confirmed MongoDB document delete did not refresh the result',
    });
  });
});
