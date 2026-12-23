import { browser, expect } from '@wdio/globals';
import { createServer, type Server, type Socket } from 'node:net';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { clickCardConnectButton, closeExtraWindows, invokeBackend } from '../helpers.js';
import { t } from '../i18n.js';
import { restoreDefaultJourneyConnection } from './journeys/connectionJourneyHelpers.js';

const CONNECTION_ID = 'e2e-pending-pg';
const CONNECTION_NAME = 'Rune Pending PostgreSQL';
const DEFAULT_CONNECTION_ID = 'conn_e2e_pg';
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'datazen-db-home-connecting-'));
const peers = new Set<Socket>();

describe('DB home connection pending', () => {
  let server: Server | undefined;
  let port = 0;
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
    server = createServer((socket) => {
      peers.add(socket);
      socket.on('close', () => peers.delete(socket));
    });
    await new Promise<void>((resolve, reject) => {
      server.once('error', reject);
      server.listen(0, '127.0.0.1', resolve);
    });
    const address = server.address();
    if (!address || typeof address === 'string')
      throw new Error('local pending server has no port');
    port = address.port;

    await invokeBackend('delete_connection', { id: CONNECTION_ID }).catch(() => {});
    await invokeBackend('save_connection', {
      config: {
        id: CONNECTION_ID,
        name: CONNECTION_NAME,
        databaseType: 'postgresql',
        host: '127.0.0.1',
        port,
        username: 'e2e',
        password: 'e2e-pending-only',
        database: 'postgres',
        sslMode: 'disable',
        connectionTimeout: 15,
      },
    });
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
    if (server) {
      for (const peer of peers) peer.destroy();
      if (server.listening) {
        await new Promise<void>((resolve) => server?.close(() => resolve()));
      }
    }
    await closeExtraWindows(mainWindow).catch(() => {});
    await browser.switchToWindow(mainWindow);
    await invokeBackend('delete_connection', { id: CONNECTION_ID }).catch(() => {});
    if (restoreDefaultConnection) await restoreDefaultJourneyConnection();
    if (originalSettings) {
      await invokeBackend('save_host_settings', { settings: originalSettings });
    }
    await browser.execute(() => location.reload()).catch(() => undefined);
    fs.rmSync(root, { recursive: true, force: true });
  });

  it('keeps the connecting state in a narrow window without showing the saved home', async () => {
    expect(await clickCardConnectButton(CONNECTION_NAME)).toBe(true);
    const connectingText = t('conn.connecting');
    await browser.waitUntil(
      async () =>
        browser.execute(
          (label: string) =>
            Array.from(document.querySelectorAll<HTMLElement>('div')).some(
              (element) =>
                element.textContent?.trim() === label &&
                element.classList.contains('text-sm') &&
                element.classList.contains('text-fg-muted') &&
                element.getBoundingClientRect().width > 0,
            ),
          connectingText,
        ),
      { timeout: 15000, interval: 100, timeoutMsg: 'connection did not stay in pending state' },
    );

    const geometryJson = await browser.execute(
      (name: string, label: string) => {
        const rect = (element: Element | null | undefined) => {
          if (!element) return null;
          const { x, y, width, height } = element.getBoundingClientRect();
          return { x, y, width, height };
        };
        const connectingLabel = Array.from(document.querySelectorAll<HTMLElement>('div')).find(
          (element) =>
            element.textContent?.trim() === label &&
            element.classList.contains('text-sm') &&
            element.classList.contains('text-fg-muted'),
        );
        const row = Array.from(document.querySelectorAll<HTMLElement>('[data-conn-item]')).find(
          (element) => element.getAttribute('data-conn-name') === name,
        );
        return JSON.stringify({
          viewport: { width: window.innerWidth, height: window.innerHeight },
          connectingPanel: rect(connectingLabel?.parentElement),
          connectingLabel: rect(connectingLabel),
          spinner: rect(document.querySelector('span.animate-spin.rounded-full')),
          navigator: rect(document.querySelector('[data-testid="connection-navigator-aside"]')),
          connectionRow: rect(row),
          connectionStatus:
            Array.from(row?.querySelectorAll<HTMLElement>('[title]') ?? [])
              .find((element) => element.getAttribute('title') === label)
              ?.getAttribute('title') ?? null,
          connectionHome: rect(document.querySelector('[data-testid="connection-workspace-home"]')),
          tableWorkspace: rect(document.querySelector('[data-testid="table-workspace"]')),
        });
      },
      CONNECTION_NAME,
      connectingText,
    );
    const geometry = JSON.parse(geometryJson as string) as {
      viewport: { width: number; height: number };
      connectingPanel: { x: number; y: number; width: number; height: number } | null;
      connectingLabel: { x: number; y: number; width: number; height: number } | null;
      spinner: { x: number; y: number; width: number; height: number } | null;
      navigator: { x: number; y: number; width: number; height: number } | null;
      connectionRow: { x: number; y: number; width: number; height: number } | null;
      connectionStatus: string | null;
      connectionHome: { x: number; y: number; width: number; height: number } | null;
      tableWorkspace: { x: number; y: number; width: number; height: number } | null;
    };
    expect(geometry.viewport).toEqual({ width: 760, height: 560 });
    expect(geometry.connectingPanel).not.toBeNull();
    expect(geometry.spinner).not.toBeNull();
    expect(geometry.connectingLabel).not.toBeNull();
    expect(geometry.navigator).not.toBeNull();
    expect(geometry.connectionRow).not.toBeNull();
    expect(geometry.connectionStatus).toBe(connectingText);
    expect(geometry.connectionHome).toBeNull();
    expect(geometry.tableWorkspace).toBeNull();

    const geometryPath = process.env.DATAZEN_E2E_DB_HOME_CONNECTING_GEOMETRY;
    if (geometryPath) {
      fs.mkdirSync(path.dirname(geometryPath), { recursive: true });
      fs.writeFileSync(geometryPath, `${JSON.stringify(geometry, null, 2)}\n`);
    }
    const shotDir = process.env.DATAZEN_E2E_DB_HOME_CONNECTING_SHOTS;
    if (shotDir) {
      fs.mkdirSync(shotDir, { recursive: true });
      await browser.saveScreenshot(
        path.join(shotDir, 'connection-home-connecting-narrow-react.png'),
      );
    }
  });
});
