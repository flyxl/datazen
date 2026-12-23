/**
 * Real React/Tauri Redis workbench checks against a private loopback Redis.
 * The Native Rune baseline is the 1440x900 Dark snapshot in the Rune evidence
 * batch dated 2026-12-22. This spec never uses an external Redis service.
 */
import { execFileSync, spawn, spawnSync, type ChildProcess } from 'node:child_process';
import { createServer } from 'node:net';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { browser, expect, $ } from '@wdio/globals';
import { clickCardConnectButton, closeExtraWindows, invokeBackend } from '../helpers.js';

const CONNECTION_ID = 'e2e-redis-workbench-dark-parity';
const CONNECTION_NAME = 'Dark Redis parity';
const PUBSUB_CHANNEL = 'rune-dark-parity';
const PUBSUB_MESSAGE = 'isolated-react-tauri-message';
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'datazen-redis-workbench-dark-'));
const artifactDir = process.env.DATAZEN_REDIS_DARK_ARTIFACTS;

interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
}

interface WorkbenchSnapshot {
  viewport: { width: number; height: number };
  tree: Rect | null;
  splitter: Rect | null;
  right: Rect | null;
  tabs: Rect | null;
  tabBarMetrics: {
    clientWidth: number;
    scrollWidth: number;
    items: Array<{ text: string; width: number; display: string }>;
  } | null;
  tabBarFits: boolean;
  pageFits: boolean;
  dark: boolean;
  selectedKey: string | null;
  selectedDb: string | null;
  visibleKeys: string[];
}

const NATIVE_DARK_1440 = {
  tree: { x: 321, y: 88, width: 360, height: 772 },
  splitter: { x: 681, y: 88, width: 4, height: 772 },
  right: { x: 685, y: 88, width: 755, height: 772 },
  tabs: { x: 685, y: 88, width: 755, height: 40 },
};

let redisHost = '127.0.0.1';
let redisPort = 0;
let redisServer = 'redis-server';
let redisCli = 'redis-cli';
let redisProcess: ChildProcess | undefined;
let ownsRedis = false;
let mainWindow = '';
let originalSettings: Record<string, unknown> | undefined;
let connectionSaved = false;

function executableAvailable(command: string): boolean {
  const result = spawnSync(command, ['--version'], { stdio: 'ignore' });
  return result.error === undefined && result.status === 0;
}

async function freeLoopbackPort(): Promise<number> {
  const listener = createServer();
  await new Promise<void>((resolve, reject) => {
    listener.once('error', reject);
    listener.listen(0, '127.0.0.1', resolve);
  });
  const address = listener.address();
  if (!address || typeof address === 'string') {
    throw new Error('Redis parity fixture did not receive a loopback port');
  }
  await new Promise<void>((resolve, reject) => {
    listener.close((error) => (error ? reject(error) : resolve()));
  });
  return address.port;
}

function redisCommand(database: number, ...args: string[]): string {
  return execFileSync(
    redisCli,
    ['-h', redisHost, '-p', String(redisPort), '-n', String(database), '--raw', ...args],
    { encoding: 'utf8', timeout: 4000, stdio: ['ignore', 'pipe', 'pipe'] },
  ).trim();
}

async function prepareRedisFixture(context: Mocha.Context): Promise<void> {
  redisServer = process.env.E2E_REDIS_SERVER ?? redisServer;
  redisCli = process.env.E2E_REDIS_CLI ?? redisCli;
  if (!executableAvailable(redisServer) || !executableAvailable(redisCli)) {
    console.warn('Skipping Redis parity: redis-server or redis-cli is unavailable');
    context.skip();
    return;
  }

  redisPort = await freeLoopbackPort();
  redisProcess = spawn(
    redisServer,
    [
      '--bind',
      '127.0.0.1',
      '--protected-mode',
      'yes',
      '--port',
      String(redisPort),
      '--dir',
      root,
      '--save',
      '',
      '--appendonly',
      'no',
      '--slowlog-log-slower-than',
      '0',
      '--slowlog-max-len',
      '128',
    ],
    { cwd: root, stdio: 'ignore' },
  );
  ownsRedis = true;

  const deadline = Date.now() + 8000;
  while (Date.now() < deadline && redisProcess.exitCode === null) {
    try {
      if (redisCommand(0, 'PING') === 'PONG') break;
    } catch {
      await new Promise((resolve) => setTimeout(resolve, 100));
    }
  }
  if (redisCommand(0, 'PING') !== 'PONG') {
    throw new Error('Private Redis parity fixture did not start');
  }

  const seed = [
    redisCommand(0, 'SET', 'native-key', 'database-zero'),
    redisCommand(1, 'SET', 'native-key', 'database-one'),
    redisCommand(0, 'RPUSH', 'native-list', 'first', 'second'),
    redisCommand(0, 'SADD', 'native-set', 'alpha', 'beta'),
    redisCommand(0, 'ZADD', 'native-zset', '4', 'member-four'),
    redisCommand(0, 'XADD', 'native-stream', '*', 'origin', 'original'),
    redisCommand(0, 'SET', 'native-ttl', 'expires-later'),
    redisCommand(0, 'EXPIRE', 'native-ttl', '1800'),
  ];
  if (seed.some((result) => result === '')) {
    throw new Error('Private Redis parity fixture did not seed expected keys');
  }
}

async function captureWorkbench(): Promise<WorkbenchSnapshot> {
  const raw = await browser.execute(() => {
    const rect = (selector: string): Rect | null => {
      const element = document.querySelector(selector);
      if (!element) return null;
      const { x, y, width, height } = element.getBoundingClientRect();
      return { x, y, width, height };
    };
    const tabBar = document.querySelector<HTMLElement>('[data-testid="redis-right-tab-bar"]');
    const selected = document.querySelector('[data-testid="redis-detail-column"]');
    return JSON.stringify({
      viewport: { width: window.innerWidth, height: window.innerHeight },
      tree: rect('[data-testid="redis-tree-pane"]'),
      splitter: rect('[data-testid="redis-split-handle"]'),
      right: rect('[data-testid="redis-right-panel"]'),
      tabs: rect('[data-testid="redis-right-tab-bar"]'),
      tabBarMetrics: tabBar
        ? {
            clientWidth: tabBar.clientWidth,
            scrollWidth: tabBar.scrollWidth,
            items: Array.from(tabBar.children).map((element) => ({
              text: element.textContent?.trim() ?? '',
              width: element.getBoundingClientRect().width,
              display: getComputedStyle(element).display,
            })),
          }
        : null,
      tabBarFits: Boolean(tabBar && tabBar.scrollWidth <= tabBar.clientWidth + 1),
      pageFits: document.documentElement.scrollWidth <= window.innerWidth + 1,
      dark: document.documentElement.classList.contains('dark'),
      selectedKey: selected?.getAttribute('data-selected-key') ?? null,
      selectedDb:
        document.querySelector('[data-testid="redis-right-context"]')?.textContent?.trim() ?? null,
      visibleKeys: Array.from(document.querySelectorAll('[data-testid^="redis-key-row-"]'))
        .map((element) => element.getAttribute('data-row-path'))
        .filter((key): key is string => key !== null),
    });
  });
  return JSON.parse(raw as string) as WorkbenchSnapshot;
}

function assertRectNear(actual: Rect | null, expected: Rect, tolerance = 2): void {
  expect(actual).not.toBeNull();
  if (!actual) return;
  for (const field of ['x', 'y', 'width', 'height'] as const) {
    expect(Math.abs(actual[field] - expected[field])).toBeLessThanOrEqual(tolerance);
  }
}

async function saveSnapshot(name: string, snapshot: WorkbenchSnapshot): Promise<void> {
  if (!artifactDir) return;
  fs.mkdirSync(artifactDir, { recursive: true });
  fs.writeFileSync(
    path.join(artifactDir, `${name}.json`),
    `${JSON.stringify(snapshot, null, 2)}\n`,
  );
  await browser.saveScreenshot(path.join(artifactDir, `${name}.png`));
}

async function clickOverviewBrowse(): Promise<void> {
  await browser.execute(() => {
    document.querySelector<HTMLButtonElement>('[data-overview-action="browseDb"]')?.click();
  });
  await browser.waitUntil(
    async () =>
      browser.execute(
        () => document.querySelector('[data-testid="redis-key-row-native-key"]') !== null,
      ),
    { timeout: 15000, interval: 100, timeoutMsg: 'Redis Browse DB did not open the key workbench' },
  );
}

async function selectKey(key: string): Promise<void> {
  const row = await $(`[data-testid="redis-key-row-${key}"]`);
  await row.waitForDisplayed({ timeout: 10000 });
  await row.click();
  await browser.waitUntil(
    async () =>
      browser.execute((selected: string) => {
        const detail = document.querySelector('[data-testid="redis-detail-column"]');
        return (
          detail?.getAttribute('data-selected-key') === selected &&
          detail.getAttribute('data-detail-state') === 'ready'
        );
      }, key),
    { timeout: 10000, interval: 100, timeoutMsg: `Redis details did not load for ${key}` },
  );
}

async function activeRedisSessionId(): Promise<string | null> {
  return browser.execute(() => {
    type SchemaRecord = { databaseType: string | null };
    const app = globalThis as typeof globalThis & {
      __schemaStore?: { getState: () => { schemas: Map<string, SchemaRecord> } };
      __panelStore?: {
        getState: () => { panels: Array<{ type: string; dbSessionId?: string }> };
      };
    };
    const panelSession = app.__panelStore
      ?.getState()
      .panels.find((panel) => panel.type === 'redis-db')?.dbSessionId;
    if (panelSession) return panelSession;
    return (
      Array.from(app.__schemaStore?.getState().schemas ?? []).find(
        ([, schema]) => schema.databaseType === 'redis',
      )?.[0] ?? null
    );
  });
}

describe('Redis workbench Dark React/Tauri parity (isolated loopback)', () => {
  before(async function () {
    mainWindow = await browser.getWindowHandle();
    await prepareRedisFixture(this);
    if (!redisPort) return;

    originalSettings = await invokeBackend<Record<string, unknown>>('get_host_settings');
    const theme =
      typeof originalSettings.theme === 'object' && originalSettings.theme !== null
        ? (originalSettings.theme as Record<string, unknown>)
        : {};
    await invokeBackend('save_host_settings', {
      settings: {
        ...originalSettings,
        language: 'en',
        safeMode: false,
        theme: { ...theme, mode: 'dark', packId: null },
      },
    });
    await invokeBackend('delete_connection', { id: CONNECTION_ID }).catch(() => {});
    await invokeBackend('save_connection', {
      config: {
        id: CONNECTION_ID,
        name: CONNECTION_NAME,
        databaseType: 'redis',
        host: redisHost,
        port: redisPort,
        username: '',
        password: '',
        database: '0',
        readOnly: false,
      },
    });
    connectionSaved = true;
    await browser.execute(() => location.reload());
    await browser.waitUntil(
      async () =>
        browser.execute(
          () => document.querySelector('[data-testid="workspace-nav-databases"]') !== null,
        ),
      { timeout: 15000, interval: 100, timeoutMsg: 'Database workspace did not reload' },
    );
  });

  after(async () => {
    if (mainWindow) {
      await closeExtraWindows(mainWindow).catch(() => {});
      await browser.switchToWindow(mainWindow).catch(() => {});
    }
    if (connectionSaved) {
      await invokeBackend('delete_connection', { id: CONNECTION_ID }).catch(() => {});
    }
    if (originalSettings) {
      await invokeBackend('save_host_settings', { settings: originalSettings }).catch(() => {});
    }
    if (mainWindow) await browser.execute(() => location.reload()).catch(() => {});
    if (ownsRedis && redisProcess && redisProcess.exitCode === null) {
      redisProcess.kill('SIGTERM');
      await new Promise<void>((resolve) => {
        const timer = setTimeout(resolve, 2000);
        redisProcess?.once('exit', () => {
          clearTimeout(timer);
          resolve();
        });
      });
    }
    fs.rmSync(root, { recursive: true, force: true });
  });

  it('compares the Native workbench and verifies real Redis tools in Dark', async () => {
    await browser.setWindowSize(1440, 900);
    expect(await clickCardConnectButton(CONNECTION_NAME)).toBe(true);
    await browser.waitUntil(
      async () =>
        browser.execute(() => {
          const card = document.querySelector('[data-overview-card="server"]');
          return (
            card?.getAttribute('data-overview-card-state') === 'ready' &&
            document.documentElement.classList.contains('dark')
          );
        }),
      {
        timeout: 20000,
        interval: 100,
        timeoutMsg: 'Dark Redis Overview did not load real INFO data',
      },
    );
    const overview = await browser.execute(() =>
      JSON.stringify({
        root: document.querySelector('[data-overview-root]') !== null,
        server:
          document
            .querySelector('[data-overview-card="server"]')
            ?.getAttribute('data-overview-card-state') ?? null,
        performance:
          document
            .querySelector('[data-overview-card="performance"]')
            ?.getAttribute('data-overview-card-state') ?? null,
      }),
    );
    expect(JSON.parse(overview as string)).toEqual({
      root: true,
      server: 'ready',
      performance: 'ready',
    });

    await clickOverviewBrowse();
    await selectKey('native-list');
    expect(redisCommand(0, 'LRANGE', 'native-list', '0', '-1')).toBe('first\nsecond');
    const listLoaded = await browser
      .waitUntil(
        async () =>
          browser.execute(() => {
            const detail = document.querySelector('[data-testid="redis-detail-column"]');
            return (
              detail?.textContent?.includes('first') === true &&
              detail.textContent.includes('second')
            );
          }),
        {
          timeout: 10000,
          interval: 100,
          timeoutMsg: 'Redis List detail did not render loaded members',
        },
      )
      .then(
        () => true,
        () => false,
      );
    if (!listLoaded) {
      const sessionId = await activeRedisSessionId();
      const direct = sessionId
        ? await invokeBackend('execute_driver_command', {
            request: {
              dbSessionId: sessionId,
              command: 'list_range',
              input: { dbIndex: 0, key: 'native-list', start: 0, stop: 99 },
            },
          }).catch((error: unknown) => ({ error: String(error) }))
        : null;
      const ui = await browser.execute(() =>
        JSON.stringify({
          detail: document.querySelector('[data-testid="redis-detail-column"]')?.textContent ?? '',
          badges: document.querySelector('[data-testid="redis-key-badges"]')?.textContent ?? '',
        }),
      );
      throw new Error(
        `Redis List detail did not load: session=${sessionId}; driver=${JSON.stringify(direct)}; ui=${ui}`,
      );
    }
    const wide = await captureWorkbench();
    expect(wide.viewport).toEqual({ width: 1440, height: 900 });
    expect(wide.dark).toBe(true);
    expect(wide.selectedKey).toBe('native-list');
    expect(wide.selectedDb).toContain('db0');
    expect(wide.visibleKeys).toEqual(
      expect.arrayContaining([
        'native-key',
        'native-list',
        'native-set',
        'native-zset',
        'native-stream',
        'native-ttl',
      ]),
    );
    await saveSnapshot('react-tauri-dark-1440-workbench-native-list', wide);
    assertRectNear(wide.tree, NATIVE_DARK_1440.tree);
    assertRectNear(wide.splitter, NATIVE_DARK_1440.splitter);
    assertRectNear(wide.right, NATIVE_DARK_1440.right);
    assertRectNear(wide.tabs, NATIVE_DARK_1440.tabs);
    expect(wide.tabBarFits).toBe(true);
    expect(wide.pageFits).toBe(true);

    const rowTypes = await browser.execute(() =>
      Object.fromEntries(
        [
          'native-key',
          'native-list',
          'native-set',
          'native-zset',
          'native-stream',
          'native-ttl',
        ].map((key) => [
          key,
          document.querySelector(`[data-testid="redis-key-row-${key}"]`)?.textContent ?? '',
        ]),
      ),
    );
    expect(rowTypes['native-key']).toContain('string');
    expect(rowTypes['native-list']).toContain('list');
    expect(rowTypes['native-set']).toContain('set');
    expect(rowTypes['native-zset']).toContain('zset');
    expect(rowTypes['native-stream']).toContain('stream');
    expect(rowTypes['native-ttl']).toMatch(/\d+\s*(s|秒)/i);

    for (const key of ['native-set', 'native-zset', 'native-stream']) await selectKey(key);

    const search = await $('[data-testid="redis-search-input"]');
    await search.setValue('native-list');
    await browser.keys('Enter');
    await browser.waitUntil(
      async () =>
        browser.execute(
          () =>
            document.querySelector('[data-testid="redis-key-row-native-list"]') !== null &&
            document.querySelector('[data-testid="redis-key-row-native-key"]') === null,
        ),
      {
        timeout: 10000,
        interval: 100,
        timeoutMsg: 'Redis key scan did not apply its exact search',
      },
    );
    await browser.keys('Escape');
    await browser.waitUntil(
      async () =>
        browser.execute(
          () => document.querySelector('[data-testid="redis-key-row-native-key"]') !== null,
        ),
      { timeout: 10000, interval: 100, timeoutMsg: 'Redis key scan did not restore all keys' },
    );

    await $('[data-testid="redis-right-tab-console"]').click();
    const consoleInput = await $('[data-testid="redis-console-input"]');
    await consoleInput.setValue('GET native-key');
    await browser.keys('Enter');
    await browser.waitUntil(
      async () =>
        browser.execute(() =>
          Array.from(document.querySelectorAll('[data-testid="redis-console-entry-result"]')).some(
            (result) => result.textContent?.includes('database-zero'),
          ),
        ),
      {
        timeout: 10000,
        interval: 100,
        timeoutMsg: 'Redis Console GET did not return the DB 0 fixture value',
      },
    );

    await $('[data-testid="redis-right-tab-monitor"]').click();
    await $('[data-testid="redis-monitor-start"]').click();
    const monitorStarted = await browser
      .waitUntil(
        async () =>
          browser.execute(
            () =>
              document
                .querySelector('[data-testid="redis-monitor-panel"]')
                ?.getAttribute('data-monitor-state') === 'running',
          ),
        { timeout: 10000, interval: 100, timeoutMsg: 'Redis MONITOR did not start' },
      )
      .then(
        () => true,
        () => false,
      );
    if (!monitorStarted) {
      const sessionId = await activeRedisSessionId();
      const driverResult = sessionId
        ? await invokeBackend('execute_driver_command', {
            request: {
              dbSessionId: sessionId,
              command: 'monitor_start',
              input: { bufferSize: 1000 },
            },
          }).catch((error: unknown) => ({ error: String(error) }))
        : null;
      const state = await browser.execute(() =>
        JSON.stringify({
          monitorState:
            document
              .querySelector('[data-testid="redis-monitor-panel"]')
              ?.getAttribute('data-monitor-state') ?? null,
          error: document.querySelector('[data-testid="redis-monitor-error"]')?.textContent ?? null,
        }),
      );
      throw new Error(
        `Redis MONITOR did not start: session=${sessionId}; driver=${JSON.stringify(driverResult)}; ui=${state}`,
      );
    }
    expect(redisCommand(0, 'GET', 'native-key')).toBe('database-zero');
    await browser.waitUntil(
      async () =>
        browser.execute(() =>
          Array.from(document.querySelectorAll('[data-testid="redis-monitor-event"]')).some(
            (event) =>
              event.getAttribute('data-command') === 'GET' &&
              event.textContent?.includes('native-key'),
          ),
        ),
      {
        timeout: 10000,
        interval: 150,
        timeoutMsg: 'Redis MONITOR did not show the real GET event',
      },
    );
    await $('[data-testid="redis-monitor-stop"]').click();
    await browser.waitUntil(
      async () =>
        browser.execute(
          () =>
            document
              .querySelector('[data-testid="redis-monitor-panel"]')
              ?.getAttribute('data-monitor-state') === 'idle',
        ),
      { timeout: 5000, interval: 100, timeoutMsg: 'Redis MONITOR did not stop' },
    );

    await $('[data-testid="redis-right-tab-pubsub"]').click();
    await $('[data-testid="redis-pubsub-channels"]').setValue(PUBSUB_CHANNEL);
    await $('[data-testid="redis-pubsub-subscribe"]').click();
    await browser.waitUntil(
      async () => redisCommand(0, 'PUBSUB', 'NUMSUB', PUBSUB_CHANNEL).split('\n').at(-1) === '1',
      {
        timeout: 10000,
        interval: 100,
        timeoutMsg: 'Redis Pub/Sub did not establish its real subscription',
      },
    );
    await $('[data-testid="redis-pubsub-publish-channel"]').setValue(PUBSUB_CHANNEL);
    await $('[data-testid="redis-pubsub-publish-message"]').setValue(PUBSUB_MESSAGE);
    await $('[data-testid="redis-pubsub-publish"]').click();
    await browser.waitUntil(
      async () =>
        browser.execute(
          (message: string) =>
            document
              .querySelector('[data-testid="redis-pubsub-messages"]')
              ?.textContent?.includes(message) ?? false,
          PUBSUB_MESSAGE,
        ),
      {
        timeout: 10000,
        interval: 100,
        timeoutMsg: 'Redis Pub/Sub did not render its real message',
      },
    );
    await $('[data-testid="redis-pubsub-unsubscribe"]').click();
    await browser.waitUntil(
      async () => redisCommand(0, 'PUBSUB', 'NUMSUB', PUBSUB_CHANNEL).split('\n').at(-1) === '0',
      { timeout: 10000, interval: 100, timeoutMsg: 'Redis Pub/Sub did not unsubscribe on request' },
    );

    await $('[data-testid="redis-right-tab-slowlog"]').click();
    await browser.waitUntil(
      async () =>
        browser.execute(
          () =>
            document
              .querySelector('[data-testid="redis-slowlog-panel"]')
              ?.getAttribute('data-slowlog-state') === 'ready',
        ),
      {
        timeout: 10000,
        interval: 100,
        timeoutMsg: 'Redis Slow log did not load real server entries',
      },
    );
    const slowlogRows = await browser.execute(
      () => document.querySelectorAll('[data-testid="redis-slowlog-row"]').length,
    );
    expect(slowlogRows).toBeGreaterThan(0);

    await browser.setWindowSize(960, 640);
    await browser.waitUntil(
      async () =>
        browser.execute(
          () =>
            window.innerWidth === 960 &&
            document.querySelector('[data-testid="redis-right-tab-bar"]') !== null,
        ),
      { timeout: 5000, interval: 100, timeoutMsg: 'Redis workbench did not resize to 960x640' },
    );
    await $('[data-testid="redis-right-tab-detail"]').click();
    await selectKey('native-list');
    const narrow = await captureWorkbench();
    expect(narrow.viewport).toEqual({ width: 960, height: 640 });
    expect(narrow.dark).toBe(true);
    expect(narrow.tree?.width).toBeGreaterThan(0);
    expect(narrow.right?.width).toBeGreaterThan(0);
    await saveSnapshot('react-tauri-dark-960-workbench-native-list', narrow);
    if (!narrow.tabBarFits) {
      throw new Error(
        `Redis tab bar overflows at 960x640: ${JSON.stringify(narrow.tabBarMetrics)}`,
      );
    }
    expect(narrow.tabBarFits).toBe(true);
    expect(narrow.pageFits).toBe(true);

    const dbOneOpened = await browser.execute(() => {
      const node = document.querySelector<HTMLElement>(
        '[data-tree-node="kv-db"][data-db-name="db1"]',
      );
      node?.click();
      return node !== null;
    });
    expect(dbOneOpened).toBe(true);
    await browser.waitUntil(
      async () =>
        browser.execute(
          () =>
            document
              .querySelector('[data-testid="redis-right-context"]')
              ?.textContent?.includes('db1') &&
            document.querySelector('[data-testid="redis-key-row-native-key"]') !== null,
        ),
      { timeout: 10000, interval: 100, timeoutMsg: 'Redis DB 1 panel did not open' },
    );
    await selectKey('native-key');
    const dbOneValue = await browser.execute(
      () => document.querySelector('[data-testid="redis-detail-column"]')?.textContent ?? '',
    );
    expect(dbOneValue).toContain('database-one');
    expect(redisCommand(1, 'GET', 'native-key')).toBe('database-one');
    expect(redisCommand(0, 'GET', 'native-key')).toBe('database-zero');
  });
});
