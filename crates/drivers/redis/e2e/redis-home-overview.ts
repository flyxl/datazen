/**
 * Redis connection-home Overview against an isolated loopback Redis.
 *
 * The page is rendered by the registered Redis `connectionHome` slot. This
 * journey exercises the real Tauri command path and captures geometry for the
 * paired Native Rune replay. It never writes to an externally supplied fixture.
 */
import { execFileSync, spawn, spawnSync, type ChildProcess } from 'node:child_process';
import { createServer } from 'node:net';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { browser, expect } from '@wdio/globals';
import { closeExtraWindows, invokeBackend } from '../../../../e2e/helpers.js';

const CONNECTION_ID = 'e2e-redis-home-overview';
const CONNECTION_NAME = 'Native Redis';
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'datazen-redis-home-overview-'));
const artifactDir = process.env.DATAZEN_REDIS_HOME_ARTIFACTS;
const externalHost = process.env.E2E_REDIS_HOME_HOST?.trim();
const externalPort = Number(process.env.E2E_REDIS_HOME_PORT ?? 0);

interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
}

interface OverviewSnapshot {
  viewport: { width: number; height: number };
  themeDark: boolean;
  connectionHome: Rect | null;
  overview: Rect | null;
  banner: Rect | null;
  grid: Rect | null;
  server: Rect | null;
  performance: Rect | null;
  navigation: Rect | null;
  version: string | null;
  mode: string | null;
  databases: string[];
  actionCount: number;
  actionRects: Array<{ id: string | null } & Rect>;
  connectionBranches: Array<{ name: string; group: string; expanded: boolean }>;
  recentArea: Rect | null;
  browseJumpState: string | null;
}

interface NavigatorSchemaDebug {
  dbSessionId: string;
  connectionId: string;
  databaseType: string | null;
  databases: string[];
  currentDatabase: string | null;
  loading: boolean;
  error: string | null;
}

let redisHost = '127.0.0.1';
let redisPort = 0;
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
    throw new Error('Redis home fixture did not receive a loopback port');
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
  if (externalHost || externalPort > 0) {
    if (!externalHost || externalHost !== '127.0.0.1' || externalPort <= 0) {
      throw new Error('External Redis home fixture must use an explicit 127.0.0.1 endpoint');
    }
    redisHost = externalHost;
    redisPort = externalPort;
    redisCli = process.env.E2E_REDIS_HOME_CLI ?? 'redis-cli';
    if (
      redisCommand(0, 'GET', 'db0-key') !== 'zero' ||
      redisCommand(2, 'GET', 'db2-key') !== 'two'
    ) {
      throw new Error('External Redis home fixture is missing the expected isolated keys');
    }
    return;
  }

  const server = process.env.E2E_REDIS_HOME_SERVER ?? 'redis-server';
  redisCli = process.env.E2E_REDIS_HOME_CLI ?? 'redis-cli';
  if (!executableAvailable(server) || !executableAvailable(redisCli)) {
    console.warn('Skipping Redis home overview: redis-server or redis-cli is unavailable');
    context.skip();
    return;
  }

  redisPort = await freeLoopbackPort();
  redisProcess = spawn(
    server,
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
    throw new Error('Isolated Redis home fixture did not start');
  }
  if (
    redisCommand(0, 'SET', 'db0-key', 'zero') !== 'OK' ||
    redisCommand(2, 'SET', 'db2-key', 'two') !== 'OK'
  ) {
    throw new Error('Isolated Redis home fixture could not be seeded');
  }
}

async function captureOverview(): Promise<OverviewSnapshot> {
  const raw = await browser.execute(() => {
    const rect = (selector: string) => {
      const element = document.querySelector(selector);
      if (!element) return null;
      const { x, y, width, height } = element.getBoundingClientRect();
      return { x, y, width, height };
    };
    const root = document.querySelector('[data-overview-root]');
    return JSON.stringify({
      viewport: { width: window.innerWidth, height: window.innerHeight },
      themeDark: document.documentElement.classList.contains('dark'),
      connectionHome: rect('[data-testid="connection-workspace-home"]'),
      overview: rect('[data-overview-root]'),
      banner: rect('[data-overview-banner]'),
      grid: rect('[data-overview-grid]'),
      server: rect('[data-overview-card="server"]'),
      performance: rect('[data-overview-card="performance"]'),
      navigation: rect('[data-overview-card="actions"]'),
      version:
        root?.querySelector('[data-overview-pill-value="version"]')?.textContent?.trim() ?? null,
      mode: root?.querySelector('[data-overview-pill-value="mode"]')?.textContent?.trim() ?? null,
      databases: Array.from(document.querySelectorAll('[data-tree-node="kv-db"]'))
        .map((element) => element.getAttribute('data-db-name'))
        .filter((name): name is string => name !== null),
      actionCount: root?.querySelectorAll('[data-overview-action]').length ?? 0,
      actionRects: Array.from(root?.querySelectorAll('[data-overview-action]') ?? []).map(
        (element) => {
          const { x, y, width, height } = element.getBoundingClientRect();
          return {
            id: element.getAttribute('data-overview-action'),
            x,
            y,
            width,
            height,
          };
        },
      ),
      connectionBranches: Array.from(
        document.querySelectorAll<HTMLElement>('[data-conn-item]'),
      ).map((element) => ({
        name: element.dataset.connName ?? '',
        group: element.dataset.connGroup ?? '',
        expanded:
          element.querySelector('button[aria-expanded]')?.getAttribute('aria-expanded') === 'true',
      })),
      recentArea: rect(
        '[data-overview-card="actions"] > div:nth-child(2) > div > div:nth-child(2)',
      ),
      browseJumpState:
        root
          ?.querySelector('[data-overview-action="browseDb"]')
          ?.getAttribute('data-overview-jump') ?? null,
    });
  });
  return JSON.parse(raw as string) as OverviewSnapshot;
}

async function navigatorSchemaDebug(): Promise<NavigatorSchemaDebug[]> {
  return browser.execute(() => {
    type SchemaEntry = Omit<NavigatorSchemaDebug, 'dbSessionId'>;
    const app = globalThis as typeof globalThis & {
      __schemaStore?: { getState: () => { schemas: Map<string, SchemaEntry> } };
    };
    return Array.from(app.__schemaStore?.getState().schemas ?? [], ([dbSessionId, schema]) => ({
      dbSessionId,
      connectionId: schema.connectionId,
      databaseType: schema.databaseType,
      databases: schema.databases,
      currentDatabase: schema.currentDatabase,
      loading: schema.loading,
      error: schema.error,
    }));
  });
}

async function disconnectFromNavigator(): Promise<void> {
  if (!mainWindow) return;
  await closeExtraWindows(mainWindow).catch(() => {});
  await browser.switchToWindow(mainWindow).catch(() => {});
  await browser
    .execute((name: string) => {
      const row = Array.from(document.querySelectorAll('[data-conn-item]')).find(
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
    }, CONNECTION_NAME)
    .catch(() => false);
  const disconnectVisible = await browser
    .waitUntil(
      async () =>
        browser.execute(
          () => document.querySelector('[data-testid="web-context-item-disconnect"]') !== null,
        ),
      { timeout: 1500, interval: 100 },
    )
    .then(
      () => true,
      () => false,
    );
  if (!disconnectVisible) return;
  await browser.execute(() => {
    document
      .querySelector<HTMLButtonElement>('[data-testid="web-context-item-disconnect"]')
      ?.click();
  });
  await browser.waitUntil(
    async () =>
      browser.execute(() => document.querySelector('[data-testid="web-context-menu"]') === null),
    { timeout: 5000, interval: 100 },
  );
}

describe('Redis connection home Overview', () => {
  before(async function () {
    mainWindow = await browser.getWindowHandle();
    await prepareRedisFixture(this);
    if (!redisPort) return;

    originalSettings = await invokeBackend<Record<string, unknown>>('get_host_settings');
    const theme =
      typeof originalSettings.theme === 'object' && originalSettings.theme !== null
        ? (originalSettings.theme as Record<string, unknown>)
        : {};
    const mode = process.env.E2E_THEME_MODE === 'dark' ? 'dark' : 'light';
    await invokeBackend('save_host_settings', {
      settings: { ...originalSettings, language: 'en', theme: { ...theme, mode } },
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
      { timeout: 15000, interval: 100, timeoutMsg: 'Databases navigation did not reload' },
    );
  });

  after(async () => {
    try {
      await disconnectFromNavigator();
    } catch {
      /* cleanup continues if the UI has already left the connection page */
    }
    if (connectionSaved) {
      await invokeBackend('delete_connection', { id: CONNECTION_ID }).catch(() => {});
    }
    if (originalSettings) {
      await invokeBackend('save_host_settings', { settings: originalSettings }).catch(() => {});
    }
    if (mainWindow) {
      await browser.switchToWindow(mainWindow).catch(() => {});
      await browser.execute(() => location.reload()).catch(() => {});
    }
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

  it('renders the live overview at two sizes and opens only the configured database', async () => {
    for (const [index, [width, height]] of [
      [1440, 900],
      [960, 640],
    ].entries()) {
      await browser.setWindowSize(width, height);
      if (index === 0) {
        await browser.waitUntil(
          async () =>
            browser.execute(
              (id: string) =>
                document.querySelector(`[data-testid="home-conn-connect-${id}"]`) !== null,
              CONNECTION_ID,
            ),
          { timeout: 15000, interval: 100, timeoutMsg: 'Redis home card did not load' },
        );
        const opened = await browser.execute((id: string) => {
          const button = document.querySelector<HTMLButtonElement>(
            `[data-testid="home-conn-connect-${id}"]`,
          );
          button?.click();
          return button !== null;
        }, CONNECTION_ID);
        expect(opened).toBe(true);
      }
      await browser.waitUntil(
        async () =>
          browser.execute(() => {
            const root = document.querySelector('[data-overview-root]');
            const state = root
              ?.querySelector('[data-overview-card="server"]')
              ?.getAttribute('data-overview-card-state');
            const version = root
              ?.querySelector('[data-overview-pill-value="version"]')
              ?.textContent?.trim();
            return state === 'ready' && Boolean(version && version !== '—');
          }),
        { timeout: 20000, interval: 100, timeoutMsg: 'Redis Overview did not load live INFO data' },
      );
      const navigatorLoaded = await browser
        .waitUntil(
          async () =>
            browser.execute(
              () => document.querySelector('[data-tree-node="kv-db"][data-db-name="db0"]') !== null,
            ),
          {
            timeout: 15000,
            interval: 100,
            timeoutMsg: 'Redis database navigator did not finish loading before comparison',
          },
        )
        .then(
          () => true,
          () => false,
        );
      if (!navigatorLoaded) {
        throw new Error(
          `Redis database navigator did not finish loading before comparison: ${JSON.stringify(await navigatorSchemaDebug())}`,
        );
      }

      const snapshot = await captureOverview();
      expect(snapshot.overview).not.toBeNull();
      expect(snapshot.themeDark).toBe(process.env.E2E_THEME_MODE === 'dark');
      expect(snapshot.banner).not.toBeNull();
      expect(snapshot.grid).not.toBeNull();
      expect(snapshot.server).not.toBeNull();
      expect(snapshot.performance).not.toBeNull();
      expect(snapshot.navigation).not.toBeNull();
      expect(snapshot.viewport).toEqual({ width, height });
      expect(snapshot.version ?? '').toMatch(/\d+\.\d+\.\d+/);
      expect(snapshot.actionCount).toBe(5);
      expect(snapshot.databases).toContain('db0');
      expect(snapshot.databases).toContain('db2');
      expect(snapshot.connectionBranches).toContainEqual({
        name: CONNECTION_NAME,
        group: '__recent__',
        expanded: false,
      });
      expect(snapshot.connectionBranches).toContainEqual({
        name: CONNECTION_NAME,
        group: '',
        expanded: true,
      });
      expect(snapshot.mode ?? '').toMatch(/standalone/i);
      expect(snapshot.browseJumpState).toBe('wired');

      if (artifactDir) {
        fs.mkdirSync(artifactDir, { recursive: true });
        fs.writeFileSync(
          path.join(artifactDir, `react-redis-home-${width}x${height}.json`),
          `${JSON.stringify(snapshot, null, 2)}\n`,
        );
      }
    }

    const openedBrowse = await browser.execute(() => {
      const action = document.querySelector<HTMLButtonElement>('[data-overview-action="browseDb"]');
      action?.click();
      return action !== null;
    });
    expect(openedBrowse).toBe(true);
    await browser.waitUntil(
      async () =>
        browser.execute(
          () => document.querySelector('[data-testid="redis-key-row-db0-key"]') !== null,
        ),
      {
        timeout: 10000,
        interval: 100,
        timeoutMsg: 'Browse DB did not load the configured database key row',
      },
    );
    const rawRouteState = await browser.execute(() =>
      JSON.stringify({
        redisTreePane: document.querySelector('[data-testid="redis-tree-pane"]') !== null,
        redisDb0KeyRow: document.querySelector('[data-testid="redis-key-row-db0-key"]') !== null,
        redisRightPanel: document.querySelector('[data-testid="redis-right-panel"]') !== null,
        selectedDatabase:
          document.querySelector('[data-testid="redis-right-context"]')?.textContent?.trim() ??
          null,
        overviewStillVisible: document.querySelector('[data-overview-root]') !== null,
        jumpHint:
          document
            .querySelector('[data-overview-jump-hint]')
            ?.getAttribute('data-overview-jump-hint') ?? null,
        bodyTail: document.body.innerText.slice(-1000),
      }),
    );
    const routeState = JSON.parse(rawRouteState as string) as {
      redisTreePane: boolean;
      redisDb0KeyRow: boolean;
      redisRightPanel: boolean;
      selectedDatabase: string | null;
      overviewStillVisible: boolean;
      jumpHint: string | null;
      bodyTail: string;
    };
    if (artifactDir) {
      fs.writeFileSync(
        path.join(artifactDir, 'react-redis-home-browse-db-route.json'),
        `${JSON.stringify(routeState, null, 2)}\n`,
      );
    }
    if (!routeState.redisTreePane || !routeState.redisDb0KeyRow || !routeState.redisRightPanel) {
      throw new Error(
        `Browse DB did not open the Redis key browser: ${JSON.stringify(routeState)}`,
      );
    }
    expect(routeState.selectedDatabase).toContain('db0');
    await browser.waitUntil(
      async () => browser.execute(() => document.body.innerText.includes('db0-key')),
      { timeout: 10000, interval: 100, timeoutMsg: 'Configured DB 0 key is not visible' },
    );
    const visibleKeys = await browser.execute(() => document.body.innerText);
    expect(visibleKeys).not.toContain('db2-key');
    expect(redisCommand(0, 'GET', 'db0-key')).toBe('zero');
    expect(redisCommand(2, 'GET', 'db2-key')).toBe('two');
  });
});
