import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { createRequire } from 'node:module';
import { expect, browser, $ } from '@wdio/globals';
import { invokeBackend, setSafeMode } from '../helpers.js';

type SqliteFile = {
  exec(sql: string): void;
  prepare(sql: string): { get(): { count: number } };
  close(): void;
};

const Sqlite = createRequire(import.meta.url)('better-sqlite3') as new (file: string) => SqliteFile;
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'datazen-r02-write-approval-'));
const databasePath = path.join(root, 'customers.sqlite');
const connectionId = `r02-write-${Date.now().toString(36)}`;
const connectionName = `R02 write approval ${Date.now().toString(36)}`;
const sql = "INSERT INTO customers VALUES (3, 'approval-fixture');";
const evidenceDirectory = process.env.DATAZEN_R02_EVIDENCE_DIR;
const E2E_THEME_MODE = process.env.E2E_THEME_MODE === 'light' ? 'light' : 'dark';

type Proposal = {
  proposalId: string;
  connectionId: string;
  database: string;
  sql: string;
  applyAllowed: boolean;
};

type Rect = [number, number, number, number] | null;

type LayoutSnapshot = {
  viewport: [number, number];
  dialog: Rect;
  header: Rect;
  body: Rect;
  footer: Rect;
  deny: Rect;
  allow: Rect;
  order: string[];
  sections: string[];
  focused: string | null;
  sql: string;
};

describe(`R02 App-wide AI write approval ${E2E_THEME_MODE} parity`, () => {
  let originalSettings: Record<string, unknown> | undefined;
  let safeModeBefore = true;

  before(async () => {
    originalSettings = await invokeBackend<Record<string, unknown>>('get_host_settings');
    safeModeBefore = originalSettings.safeMode !== false;
    const currentTheme =
      typeof originalSettings.theme === 'object' && originalSettings.theme !== null
        ? (originalSettings.theme as Record<string, unknown>)
        : {};
    await invokeBackend('save_host_settings', {
      settings: {
        ...originalSettings,
        language: 'en',
        safeMode: false,
        theme: { ...currentTheme, mode: E2E_THEME_MODE, packId: null },
      },
    });
    await setSafeMode(false);

    const fixture = new Sqlite(databasePath);
    try {
      fixture.exec(
        "CREATE TABLE customers (id INTEGER PRIMARY KEY, customer_name TEXT NOT NULL); INSERT INTO customers VALUES (1, 'fixture-ada'), (2, 'fixture-lin');",
      );
    } finally {
      fixture.close();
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
        database: databasePath,
        group: 'E2E',
        sslMode: 'disable',
        readOnly: false,
      },
    });
    await browser.refresh();
    await $('[data-testid="workspace-nav-databases"]').waitForDisplayed({ timeout: 15000 });
    const renderedDark = await browser.execute(() =>
      document.documentElement.classList.contains('dark'),
    );
    expect(renderedDark).toBe(E2E_THEME_MODE === 'dark');
  });

  after(async () => {
    await browser
      .execute(() => {
        document
          .querySelector<HTMLButtonElement>('[data-testid="ai-write-proposal-deny"]')
          ?.click();
      })
      .catch(() => undefined);
    await invokeBackend('delete_connection', { id: connectionId }).catch(() => undefined);
    if (originalSettings) {
      await invokeBackend('save_host_settings', { settings: originalSettings }).catch(
        () => undefined,
      );
      await setSafeMode(safeModeBefore).catch(() => undefined);
    }
    await browser.refresh().catch(() => undefined);
    fs.rmSync(root, { recursive: true, force: true });
  });

  it('opens from the real Tauri proposal event, traps keyboard focus, and respects read-only state', async () => {
    const opener = await $('[data-testid="workspace-nav-databases"]');
    await browser.execute(() => {
      document.querySelector<HTMLElement>('[data-testid="workspace-nav-databases"]')?.focus();
    });
    expect(await opener.isFocused()).toBe(true);

    await browser.setWindowSize(960, 640);
    await openProposal();
    const wide = await layoutSnapshot();
    assertLayout(wide, [960, 640]);
    expect(wide.sql).toBe(sql);
    expect(wide.sections).toEqual(['connection', 'database', 'sql', 'impact']);
    expect(wide.focused).toBe('ai-write-proposal-deny');
    await saveSnapshot(`react-r02-write-approval-${E2E_THEME_MODE}-960x640`, wide);

    await dispatchKey('Escape');
    await $('[data-testid="ai-write-proposal-dialog"]').waitForExist({
      reverse: true,
      timeout: 5000,
    });
    expect(await opener.isFocused()).toBe(true);
    expect(customerCount()).toBe(2);

    await invokeBackend('save_connection', {
      config: {
        id: connectionId,
        name: connectionName,
        databaseType: 'sqlite',
        host: '',
        port: 0,
        username: '',
        password: '',
        database: databasePath,
        group: 'E2E',
        sslMode: 'disable',
        readOnly: true,
      },
    });
    await browser.setWindowSize(640, 480);
    await openProposal(false);
    const narrowReadOnly = await layoutSnapshot();
    assertLayout(narrowReadOnly, [640, 480]);
    expect(narrowReadOnly.sections).toEqual([
      'connection',
      'database',
      'read-only warning',
      'sql',
      'impact',
    ]);
    expect(await $('[data-testid="ai-write-proposal-readonly-warning"]').isDisplayed()).toBe(true);
    expect(await $('[data-testid="ai-write-proposal-allow"]').isEnabled()).toBe(false);
    expect(narrowReadOnly.focused).toBe('ai-write-proposal-deny');
    await saveSnapshot(
      `react-r02-write-approval-readonly-${E2E_THEME_MODE}-640x480`,
      narrowReadOnly,
    );

    await dispatchKey('Tab', true);
    expect(await activeTestId()).toBe('ai-write-proposal-deny');
    await dispatchKey('Tab');
    expect(await activeTestId()).toBe('ai-write-proposal-deny');
    await dispatchKey('Escape');
    await $('[data-testid="ai-write-proposal-dialog"]').waitForExist({
      reverse: true,
      timeout: 5000,
    });
    expect(await opener.isFocused()).toBe(true);
    expect(customerCount()).toBe(2);

    await invokeBackend('save_connection', {
      config: {
        id: connectionId,
        name: connectionName,
        databaseType: 'sqlite',
        host: '',
        port: 0,
        username: '',
        password: '',
        database: databasePath,
        group: 'E2E',
        sslMode: 'disable',
        readOnly: false,
      },
    });
    await openProposal();
    const narrowWritable = await layoutSnapshot();
    assertLayout(narrowWritable, [640, 480]);
    expect(narrowWritable.sections).toEqual(['connection', 'database', 'sql', 'impact']);
    expect(await $('[data-testid="ai-write-proposal-allow"]').isEnabled()).toBe(true);
    await saveSnapshot(`react-r02-write-approval-${E2E_THEME_MODE}-640x480`, narrowWritable);

    await dispatchKey('Tab', true);
    expect(await activeTestId()).toBe('ai-write-proposal-allow');
    await dispatchKey('Tab');
    expect(await activeTestId()).toBe('ai-write-proposal-deny');
    await $('[data-testid="ai-write-proposal-allow"]').click();
    await $('[data-testid="ai-write-applied-receipt"]').waitForDisplayed({ timeout: 10000 });
    expect(await $('[data-testid="ai-write-applied-receipt"]').getText()).toContain('1 row');
    expect(customerCount()).toBe(3);
    await browser.waitUntil(() => opener.isFocused(), { timeout: 5000 });
  });
});

async function openProposal(expectedApplyAllowed = true): Promise<void> {
  const proposal = await invokeBackend<Proposal>('ai_propose_write', {
    connectionId,
    database: 'main',
    sql,
    previousSql: null,
  });
  expect(proposal.connectionId).toBe(connectionId);
  expect(proposal.database).toBe('main');
  expect(proposal.sql).toBe(sql);
  expect(proposal.applyAllowed).toBe(expectedApplyAllowed);
  await $('[data-testid="ai-write-proposal-dialog"]').waitForDisplayed({ timeout: 10000 });
}

async function layoutSnapshot(): Promise<LayoutSnapshot> {
  return browser.execute(() => {
    const rect = (element: Element | null): Rect => {
      if (!element) return null;
      const box = element.getBoundingClientRect();
      return [box.x, box.y, box.width, box.height].map(
        (value) => Math.round(value * 100) / 100,
      ) as [number, number, number, number];
    };
    const dialog = document.querySelector<HTMLElement>('[data-testid="ai-write-proposal-dialog"]');
    const children = dialog ? Array.from(dialog.children) : [];
    const body = children[1] as HTMLElement | undefined;
    const footer = children[2] as HTMLElement | undefined;
    const footerButtons = footer
      ? Array.from(footer.querySelectorAll<HTMLButtonElement>('button'))
      : [];
    const bodyOrder = [
      ['connection', body?.querySelector('[data-testid="ai-write-proposal-connection"]')],
      ['database', body?.querySelector('[data-testid="ai-write-proposal-database"]')],
      [
        'read-only warning',
        body?.querySelector('[data-testid="ai-write-proposal-readonly-warning"]'),
      ],
      ['sql', body?.querySelector('[data-testid="ai-write-proposal-sql"]')],
      ['impact', body?.querySelector('[data-testid="ai-write-proposal-impact"]')],
    ] as const;
    return {
      viewport: [window.innerWidth, window.innerHeight],
      dialog: rect(dialog),
      header: rect(children[0] ?? null),
      body: rect(body ?? null),
      footer: rect(footer ?? null),
      deny: rect(footerButtons[0] ?? null),
      allow: rect(footerButtons[1] ?? null),
      order: footerButtons.map((button) => button.dataset.testid ?? ''),
      sections: bodyOrder.filter(([, element]) => element !== null).map(([name]) => name),
      focused: (document.activeElement as HTMLElement | null)?.dataset.testid ?? null,
      sql: body?.querySelector('[data-testid="ai-write-proposal-sql"]')?.textContent?.trim() ?? '',
    };
  });
}

function assertLayout(snapshot: LayoutSnapshot, viewport: [number, number]): void {
  expect(snapshot.viewport).toEqual(viewport);
  expect(snapshot.dialog).not.toBeNull();
  expect(snapshot.header).not.toBeNull();
  expect(snapshot.body).not.toBeNull();
  expect(snapshot.footer).not.toBeNull();
  expect(snapshot.deny).not.toBeNull();
  expect(snapshot.allow).not.toBeNull();
  const dialog = snapshot.dialog!;
  const deny = snapshot.deny!;
  const allow = snapshot.allow!;
  expect(dialog[0]).toBeGreaterThanOrEqual(0);
  expect(dialog[1]).toBeGreaterThanOrEqual(0);
  expect(dialog[0] + dialog[2]).toBeLessThanOrEqual(viewport[0]);
  expect(dialog[1] + dialog[3]).toBeLessThanOrEqual(viewport[1]);
  expect(Math.abs(dialog[0] + dialog[2] / 2 - viewport[0] / 2)).toBeLessThanOrEqual(1);
  expect(Math.abs(dialog[1] + dialog[3] / 2 - viewport[1] / 2)).toBeLessThanOrEqual(1);
  expect(snapshot.order).toEqual(['ai-write-proposal-deny', 'ai-write-proposal-allow']);
  expect(deny[0]).toBeLessThan(allow[0]);
  expect(Math.abs(deny[1] - allow[1])).toBeLessThanOrEqual(1);
  for (const button of [deny, allow]) {
    expect(button[0]).toBeGreaterThanOrEqual(dialog[0]);
    expect(button[0] + button[2]).toBeLessThanOrEqual(dialog[0] + dialog[2]);
    expect(button[1] + button[3]).toBeLessThanOrEqual(dialog[1] + dialog[3]);
  }
}

async function dispatchKey(key: string, shiftKey = false): Promise<void> {
  await browser.execute(
    (pressedKey: string, withShift: boolean) => {
      const active = document.activeElement;
      active?.dispatchEvent(
        new KeyboardEvent('keydown', {
          key: pressedKey,
          shiftKey: withShift,
          bubbles: true,
          cancelable: true,
        }),
      );
    },
    key,
    shiftKey,
  );
}

async function activeTestId(): Promise<string | null> {
  return browser.execute(
    () => (document.activeElement as HTMLElement | null)?.dataset.testid ?? null,
  );
}

function customerCount(): number {
  const fixture = new Sqlite(databasePath);
  try {
    return fixture.prepare('SELECT COUNT(*) AS count FROM customers').get().count;
  } finally {
    fixture.close();
  }
}

async function saveSnapshot(name: string, snapshot: LayoutSnapshot): Promise<void> {
  if (!evidenceDirectory) return;
  fs.mkdirSync(evidenceDirectory, { recursive: true });
  fs.writeFileSync(
    path.join(evidenceDirectory, `${name}.json`),
    `${JSON.stringify(snapshot, null, 2)}\n`,
  );
  await browser.saveScreenshot(path.join(evidenceDirectory, `${name}.png`));
}
