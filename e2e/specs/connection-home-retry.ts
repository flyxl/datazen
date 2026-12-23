import { browser, $, expect } from '@wdio/globals';
import { createRequire } from 'node:module';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {
  clickCardConnectButton,
  closeExtraWindows,
  invokeBackend,
  waitForTableInSidebar,
} from '../helpers.js';
import { t } from '../i18n.js';
import { restoreDefaultJourneyConnection } from './journeys/connectionJourneyHelpers.js';

const CONNECTION_ID = 'e2e-sqlite';
const CONNECTION_NAME = 'Rune SQLite E2E';
const DEFAULT_CONNECTION_ID = 'conn_e2e_pg';
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'datazen-db-home-retry-'));
const databasePath = path.join(root, 'available-later', 'recovered.sqlite');
const require = createRequire(import.meta.url);

interface SQLiteFixtureDatabase {
  exec(sql: string): void;
  close(): void;
}

interface SQLiteFixtureConstructor {
  new (filename: string): SQLiteFixtureDatabase;
}

function createRecoveredDatabase(): void {
  const Database = require('better-sqlite3') as SQLiteFixtureConstructor;
  const database = new Database(databasePath);
  try {
    database.exec(`
      CREATE TABLE customers (id INTEGER PRIMARY KEY, customer_name TEXT NOT NULL);
      INSERT INTO customers VALUES (1, 'fixture-ada'), (2, 'fixture-lin');
    `);
  } finally {
    database.close();
  }
}

describe('DB home connection retry', () => {
  let mainWindow: string;
  let originalSettings: Record<string, unknown> | undefined;
  let restoreDefaultConnection = false;

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    originalSettings = await invokeBackend<Record<string, unknown>>('get_host_settings');
    const theme =
      typeof originalSettings.theme === 'object' && originalSettings.theme !== null
        ? (originalSettings.theme as Record<string, unknown>)
        : {};
    const mode = process.env.E2E_THEME_MODE === 'dark' ? 'dark' : 'light';
    await invokeBackend('save_host_settings', {
      settings: { ...originalSettings, language: 'zh-CN', theme: { ...theme, mode } },
    });
    const connections = await invokeBackend<Array<{ id: string }>>('get_connections');
    restoreDefaultConnection = connections.some(({ id }) => id === DEFAULT_CONNECTION_ID);
    if (restoreDefaultConnection) {
      await invokeBackend('delete_connection', { id: DEFAULT_CONNECTION_ID });
    }
    await invokeBackend('delete_connection', { id: CONNECTION_ID }).catch(() => {});
    await invokeBackend('save_connection', {
      config: {
        id: CONNECTION_ID,
        name: CONNECTION_NAME,
        databaseType: 'sqlite',
        host: '',
        port: 0,
        username: '',
        password: '',
        database: databasePath,
        sslMode: 'disable',
      },
    });
    await browser.execute(() => location.reload());
    await $('[data-testid="workspace-nav-databases"]').waitForDisplayed({ timeout: 15000 });
  });

  after(async () => {
    await closeExtraWindows(mainWindow).catch(() => {});
    await browser.switchToWindow(mainWindow);
    await browser.execute((name: string) => {
      const row = Array.from(document.querySelectorAll<HTMLElement>('[data-conn-item]')).find(
        (item) => item.getAttribute('data-conn-name') === name,
      );
      row?.dispatchEvent(
        new MouseEvent('contextmenu', {
          bubbles: true,
          cancelable: true,
          button: 2,
          clientX: 8,
          clientY: 8,
        }),
      );
    }, CONNECTION_NAME);
    const disconnectVisible = await browser
      .waitUntil(
        async () =>
          browser.execute(
            () => document.querySelector('[data-testid="web-context-item-disconnect"]') !== null,
          ),
        { timeout: 1500, interval: 100, timeoutMsg: 'connection is not live' },
      )
      .then(
        () => true,
        () => false,
      );
    if (disconnectVisible) {
      await browser.execute(() => {
        document
          .querySelector<HTMLButtonElement>('[data-testid="web-context-item-disconnect"]')
          ?.click();
      });
      await browser.waitUntil(
        async () =>
          browser.execute(
            () => document.querySelector('[data-testid="web-context-menu"]') === null,
          ),
        { timeout: 5000, interval: 100, timeoutMsg: 'Disconnect menu did not close' },
      );
    }
    await invokeBackend('delete_connection', { id: CONNECTION_ID }).catch(() => {});
    if (restoreDefaultConnection) await restoreDefaultJourneyConnection();
    if (originalSettings) {
      await invokeBackend('save_host_settings', { settings: originalSettings });
    }
    await browser.execute(() => location.reload()).catch(() => undefined);
    fs.rmSync(root, { recursive: true, force: true });
  });

  it('retries a failed connection after its database path becomes available', async () => {
    expect(await clickCardConnectButton(CONNECTION_NAME)).toBe(true);

    const retryText = t('common.retry');
    await browser.waitUntil(
      async () =>
        browser.execute((label: string) => {
          const button = Array.from(document.querySelectorAll('button')).find(
            (item) => item.textContent?.trim() === label,
          );
          return button !== undefined && button.getBoundingClientRect().width > 0;
        }, retryText),
      { timeout: 15000, interval: 100, timeoutMsg: 'failed connection did not expose Retry' },
    );
    const hasNoQueryAction = await browser.execute(
      () => document.querySelector('[data-testid="home-quick-new-query"]') === null,
    );
    expect(hasNoQueryAction).toBe(true);

    const retryLayoutJson = await browser.execute(
      (label: string, closeLabel: string) => {
        const retry = Array.from(document.querySelectorAll('button')).find(
          (item) => item.textContent?.trim() === label,
        );
        const close = Array.from(document.querySelectorAll('button')).find(
          (item) => item.textContent?.trim() === closeLabel,
        );
        const box = (element: Element | null) => {
          if (!element) return null;
          const { x, y, width, height } = element.getBoundingClientRect();
          return { x, y, width, height };
        };
        return JSON.stringify({
          error: box(retry?.parentElement?.parentElement ?? null),
          home: box(document.querySelector('[data-testid="connection-workspace-home"]')),
          retry: box(retry ?? null),
          close: box(close ?? null),
          viewport: { width: window.innerWidth, height: window.innerHeight },
        });
      },
      retryText,
      t('common.close'),
    );
    const retryLayout = JSON.parse(retryLayoutJson as string) as {
      error: { x: number; y: number; width: number; height: number } | null;
      home: { x: number; y: number; width: number; height: number } | null;
      retry: { x: number; y: number; width: number; height: number } | null;
      close: { x: number; y: number; width: number; height: number } | null;
      viewport: { width: number; height: number };
    };
    if (!retryLayout.error || !retryLayout.home || !retryLayout.retry || !retryLayout.close) {
      throw new Error('failed connection layout did not expose its panel, actions, and home');
    }
    expect(Math.abs(retryLayout.error.height - retryLayout.home.height)).toBeLessThan(4);
    expect(
      Math.abs(retryLayout.error.y + retryLayout.error.height - retryLayout.home.y),
    ).toBeLessThan(4);
    const geometryPath = process.env.DATAZEN_E2E_DB_HOME_GEOMETRY;
    if (geometryPath) {
      fs.mkdirSync(path.dirname(geometryPath), { recursive: true });
      fs.writeFileSync(geometryPath, `${JSON.stringify(retryLayout, null, 2)}\n`);
    }

    const shotDir = process.env.DATAZEN_E2E_DB_HOME_SHOTS;
    if (shotDir) {
      fs.mkdirSync(shotDir, { recursive: true });
      await browser.saveScreenshot(path.join(shotDir, 'connection-home-retry-error-react.png'));
    }

    fs.mkdirSync(path.dirname(databasePath), { recursive: true });
    createRecoveredDatabase();
    await browser.execute((label: string) => {
      const button = Array.from(document.querySelectorAll('button')).find(
        (item) => item.textContent?.trim() === label,
      );
      button?.click();
    }, retryText);

    await browser.waitUntil(
      async () =>
        browser.execute((label: string) => {
          const retryStillVisible = Array.from(document.querySelectorAll('button')).some(
            (item) => item.textContent?.trim() === label && item.getBoundingClientRect().width > 0,
          );
          return (
            document.querySelector('[data-testid="home-quick-new-query"]') !== null &&
            !retryStillVisible
          );
        }, retryText),
      { timeout: 20000, interval: 100, timeoutMsg: 'retry did not reach the connected home' },
    );
    const homeText = await browser.execute(
      () => document.querySelector('[data-testid="connection-workspace-home"]')?.textContent ?? '',
    );
    expect(homeText).toContain(CONNECTION_NAME);
    const retryDismissed = await browser.execute(
      (label: string) =>
        !Array.from(document.querySelectorAll('button')).some(
          (item) => item.textContent?.trim() === label,
        ),
      retryText,
    );
    expect(retryDismissed).toBe(true);
    await waitForTableInSidebar('customers');
    await browser.waitUntil(
      async () =>
        browser.execute(() =>
          Boolean(document.querySelector('[data-section-header][data-section="recent"]')),
        ),
      { timeout: 10000, timeoutMsg: 'connected profile was not refreshed into Recent' },
    );
    const connectedLayout = await browser.execute(() => {
      const rect = (element: Element | null | undefined) => {
        if (!element) return null;
        const { x, y, width, height } = element.getBoundingClientRect();
        return { x, y, width, height };
      };
      const home = document.querySelector('[data-testid="connection-workspace-home"]');
      const content = home?.firstElementChild;
      const quickActions = content?.children.item(1) ?? null;
      const navigator = document.querySelector('[data-testid="connection-navigator-aside"]');
      const table = navigator
        ? Array.from(
            navigator.querySelectorAll<HTMLElement>(
              '[data-testid="schema-tree-node"][data-tree-node="table"]',
            ),
          ).find((node) => node.getAttribute('data-item-name') === 'customers')
        : null;
      return {
        viewport: { width: window.innerWidth, height: window.innerHeight },
        home: rect(home),
        banner: rect(content?.firstElementChild),
        quickActions: rect(quickActions),
        quickCards: Array.from(
          quickActions?.querySelectorAll<HTMLElement>('[data-testid^="home-quick-"]') ?? [],
        ).map((card) => ({
          key: card.getAttribute('data-testid'),
          bounds: rect(card),
        })),
        navigator: rect(navigator),
        customers: rect(table),
        recentSectionVisible: Boolean(
          navigator?.querySelector('[data-section-header][data-section="recent"]'),
        ),
        recentPanelsVisible: Boolean(
          document.querySelector('[data-testid="recent-panels-section"]'),
        ),
        recentQueriesVisible: Boolean(
          document.querySelector('[data-testid="home-recent-queries-section"]'),
        ),
      };
    });
    const quickCardIds = connectedLayout.quickCards.map((card) => card.key);
    expect(quickCardIds).toEqual([
      'home-quick-new-query',
      'home-quick-new-table',
      'home-quick-er-diagram',
      'home-quick-objects',
    ]);
    for (const card of connectedLayout.quickCards) {
      const height = card.bounds?.height;
      if (typeof height !== 'number') throw new Error(`${card.key} has no measured bounds`);
      expect(Math.abs(height - 88)).toBeLessThan(1);
    }
    const columns =
      connectedLayout.viewport.width >= 768 ? 4 : connectedLayout.viewport.width >= 640 ? 2 : 1;
    const rowPositions = new Set(
      connectedLayout.quickCards
        .map((card) => card.bounds?.y)
        .filter((y): y is number => typeof y === 'number'),
    );
    const expectedRows = Math.ceil(connectedLayout.quickCards.length / columns);
    expect(rowPositions.size).toBe(expectedRows);
    const quickActionsHeight = connectedLayout.quickActions?.height;
    if (typeof quickActionsHeight !== 'number') {
      throw new Error('connected home quick actions are missing from the layout snapshot');
    }
    const expectedQuickActionsHeight = 116 + (expectedRows - 1) * 100;
    const connectedGeometryPath = process.env.DATAZEN_E2E_DB_HOME_CONNECTED_GEOMETRY;
    if (connectedGeometryPath) {
      fs.mkdirSync(path.dirname(connectedGeometryPath), { recursive: true });
      fs.writeFileSync(
        connectedGeometryPath,
        `${JSON.stringify(
          {
            ...connectedLayout,
            quickActionGrid: {
              columns,
              rows: expectedRows,
              expectedHeight: expectedQuickActionsHeight,
            },
          },
          null,
          2,
        )}\n`,
      );
    }
    expect(Math.abs(quickActionsHeight - expectedQuickActionsHeight)).toBeLessThan(1);
    expect(connectedLayout.recentSectionVisible).toBe(true);

    if (shotDir) {
      await browser.saveScreenshot(path.join(shotDir, 'connection-home-retry-connected-react.png'));
    }
  });
});
