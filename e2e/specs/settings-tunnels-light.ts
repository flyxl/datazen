import { expect, browser, $ } from '@wdio/globals';
import { randomUUID } from 'node:crypto';
import fs from 'node:fs';
import net, { type Server } from 'node:net';
import path from 'node:path';
import { closeExtraWindows, invokeBackend, openSettingsInMainWindow } from '../helpers.js';
import { t } from '../i18n.js';

type TunnelSummary = {
  id: string;
  name: string;
  kind: string;
};

type StoredTunnel = {
  id: string;
  name: string;
  kind: string;
  ssh?: {
    host: string;
    port: number;
    username: string;
    authMethod: string;
    password?: string;
  };
  httpProxy?: {
    host: string;
    port: number;
    username?: string;
    password?: string;
  };
  websocket?: {
    url: string;
    mode: string;
    authToken?: string;
    connectTimeoutSecs?: number;
  };
};

type ConnectionRecord = Record<string, unknown> & {
  id: string;
  name: string;
  tunnelId?: string;
};

function isolatedProfileRoot(favoritesRoot: string): string {
  const root = path.dirname(path.resolve(favoritesRoot));
  const name = path.basename(root);
  if (
    path.dirname(root) !== path.resolve(process.cwd(), 'e2e') ||
    !(name === '.app-data' || /^\.app-data-port\d+$/.test(name))
  ) {
    throw new Error('refusing to inspect files outside the isolated E2E profile');
  }
  return root;
}

function readBytesIfPresent(filePath: string): Buffer | undefined {
  return fs.existsSync(filePath) ? fs.readFileSync(filePath) : undefined;
}

function readStoredTunnels(filePath: string): StoredTunnel[] {
  return JSON.parse(fs.readFileSync(filePath, 'utf8')) as StoredTunnel[];
}

async function startRejectingHttpProxy(): Promise<{ server: Server; port: number }> {
  const server = net.createServer((socket) => {
    socket.once('data', () => {
      socket.end('HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n');
    });
  });
  await new Promise<void>((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', resolve);
  });
  const address = server.address();
  if (!address || typeof address === 'string') throw new Error('local proxy fixture has no port');
  return { server, port: address.port };
}

async function stopServer(server: Server | undefined): Promise<void> {
  if (!server?.listening) return;
  await new Promise<void>((resolve, reject) => {
    server.close((error) => (error ? reject(error) : resolve()));
  });
}

async function selectTunnelKind(label: string): Promise<void> {
  await $('[data-testid="tunnel-edit-kind"]').click();
  const list = await $('[data-testid="select-listbox"]');
  await list.waitForDisplayed({ timeout: 5000 });
  await browser.execute((optionLabel: string) => {
    const listbox = document.querySelector('[data-testid="select-listbox"]');
    const option = Array.from(listbox?.children ?? []).find((element) =>
      (element.textContent ?? '').includes(optionLabel),
    );
    if (!option) throw new Error(`Tunnel kind option not found: ${optionLabel}`);
    option.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true }));
  }, label);
  await browser.pause(200);
}

describe('Settings Tunnels Light (React/Tauri headless)', () => {
  let mainWindow: string;
  let originalSize: { width: number; height: number };
  let profileRoot: string;
  let createdTunnelId: string | undefined;
  let referenceConnectionId: string | undefined;
  let proxyServer: Server | undefined;

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    originalSize = await browser.getWindowSize();
    const favoritesRoot = await invokeBackend<string>('get_favorites_root');
    profileRoot = isolatedProfileRoot(favoritesRoot);
    const existing = await invokeBackend<TunnelSummary[]>('get_tunnel_summaries');
    if (existing.length !== 0) {
      throw new Error('expected the isolated E2E profile to have no saved tunnel fixtures');
    }
    await openSettingsInMainWindow('tunnels');
  });

  after(async () => {
    try {
      if (referenceConnectionId) {
        await invokeBackend('delete_connection', { id: referenceConnectionId });
      }
      if (createdTunnelId) {
        await invokeBackend('delete_tunnel', { id: createdTunnelId });
      }
    } catch {
      // The tested confirmation path may already have removed both fixtures.
    }
    try {
      await browser.setWindowSize(originalSize.width, originalSize.height);
      await closeExtraWindows(mainWindow);
    } catch {
      // Preserve the actual test result if the runner is already shutting down.
    }
    await stopServer(proxyServer);
  });

  it('validates, persists, probes, edits, and safely removes a referenced tunnel', async () => {
    const tunnelsPath = path.join(profileRoot, 'tunnels.json');
    const connectionsPath = path.join(profileRoot, 'connections.json');
    const initialTunnels = readBytesIfPresent(tunnelsPath);
    const initialConnections = readBytesIfPresent(connectionsPath);
    const originalWindowSize = await browser.getWindowSize();

    try {
      await browser.setWindowSize(1440, 900);
      await $('[data-testid="settings-tunnels-section"]').waitForDisplayed({ timeout: 10000 });
      await $('[data-testid="tunnel-list-empty"]').waitForDisplayed({ timeout: 10000 });
      await $('[data-testid="tunnel-create"]').click();
      await $('[data-testid="tunnel-edit-dialog"]').waitForDisplayed({ timeout: 5000 });
      await selectTunnelKind(t('settings.tunnels.kind.httpProxy'));

      const host = await $('[data-testid="new-conn-http-proxy-host"]');
      const port = await $('[data-testid="new-conn-http-proxy-port"]');
      await host.waitForDisplayed({ timeout: 5000 });
      const desktopFields = await browser.execute(() => {
        const get = (selector: string) => {
          const element = document.querySelector<HTMLElement>(selector);
          if (!element) throw new Error(`Missing ${selector}`);
          const rect = element.getBoundingClientRect();
          return { x: rect.x, y: rect.y, width: rect.width, height: rect.height };
        };
        return {
          host: get('[data-testid="new-conn-http-proxy-host"]'),
          port: get('[data-testid="new-conn-http-proxy-port"]'),
        };
      });
      expect(Math.abs(desktopFields.host.y - desktopFields.port.y)).toBeLessThanOrEqual(1);
      expect(desktopFields.port.x).toBeGreaterThan(desktopFields.host.x);

      await browser.setWindowSize(767, 800);
      await browser.pause(200);
      const narrowFields = await browser.execute(() => {
        const get = (selector: string) => {
          const element = document.querySelector<HTMLElement>(selector);
          if (!element) throw new Error(`Missing ${selector}`);
          const rect = element.getBoundingClientRect();
          return { x: rect.x, y: rect.y };
        };
        return {
          host: get('[data-testid="new-conn-http-proxy-host"]'),
          port: get('[data-testid="new-conn-http-proxy-port"]'),
        };
      });
      expect(Math.abs(narrowFields.host.x - narrowFields.port.x)).toBeLessThanOrEqual(1);
      expect(narrowFields.port.y).toBeGreaterThan(narrowFields.host.y);
      await browser.setWindowSize(1440, 900);

      const testName = `Local HTTP proxy ${randomUUID().slice(0, 8)}`;
      await $('[data-testid="tunnel-edit-name"]').setValue(testName);
      await host.setValue('127.0.0.1');
      await port.setValue('0');
      await expect(await $('[data-testid="tunnel-edit-save"]')).toBeDisabled();
      await $('[data-testid="tunnel-edit-hint"]').waitForDisplayed({ timeout: 5000 });
      expect(readBytesIfPresent(tunnelsPath)).toEqual(initialTunnels);
      await $('[data-testid="tunnel-edit-cancel"]').click();
      await $('[data-testid="tunnel-edit-dialog"]').waitForDisplayed({
        reverse: true,
        timeout: 5000,
      });
      expect(readBytesIfPresent(tunnelsPath)).toEqual(initialTunnels);
      expect(readBytesIfPresent(connectionsPath)).toEqual(initialConnections);

      const proxy = await startRejectingHttpProxy();
      proxyServer = proxy.server;
      await $('[data-testid="tunnel-create"]').click();
      await $('[data-testid="tunnel-edit-dialog"]').waitForDisplayed({ timeout: 5000 });
      await selectTunnelKind(t('settings.tunnels.kind.httpProxy'));
      await $('[data-testid="tunnel-edit-name"]').setValue(testName);
      await $('[data-testid="new-conn-http-proxy-host"]').setValue('127.0.0.1');
      await $('[data-testid="new-conn-http-proxy-port"]').setValue(String(proxy.port));
      await $('[data-testid="new-conn-http-proxy-username"]').setValue('fixture-user');
      const secret = `tunnel-secret-${randomUUID()}`;
      await $('[data-testid="new-conn-http-proxy-password"]').setValue(secret);
      await $('[data-testid="tunnel-edit-save"]').click();
      await $('[data-testid="tunnel-edit-dialog"]').waitForDisplayed({
        reverse: true,
        timeout: 10000,
      });

      let saved = await invokeBackend<TunnelSummary[]>('get_tunnel_summaries');
      expect(saved).toHaveLength(1);
      expect(saved[0]?.name).toBe(testName);
      expect(saved[0]?.kind).toBe('httpProxy');
      createdTunnelId = saved[0]?.id;
      if (!createdTunnelId) throw new Error('saved tunnel did not return an id');
      const savedRow = await $(`li[data-testid="tunnel-row"][data-tunnel-id="${createdTunnelId}"]`);
      await savedRow.waitForDisplayed({ timeout: 5000 });

      const savedBytes = fs.readFileSync(tunnelsPath);
      const [stored] = readStoredTunnels(tunnelsPath);
      expect(stored?.httpProxy?.password).toBeDefined();
      expect(stored?.httpProxy?.password).not.toBe(secret);
      expect(savedBytes.includes(Buffer.from(secret))).toBe(false);
      expect(fs.statSync(tunnelsPath).mode & 0o777).toBe(0o600);
      const renderedText = await browser.execute(() => document.body.innerText);
      expect(renderedText).not.toContain(secret);

      await $(`[data-testid="tunnel-test-${createdTunnelId}"]`).click();
      await $('[data-testid="tunnel-test-dialog"]').waitForDisplayed({ timeout: 5000 });
      await $('[data-testid="tunnel-test-host"]').setValue('127.0.0.1');
      await $('[data-testid="tunnel-test-port"]').setValue('5432');
      await $('[data-testid="tunnel-test-run"]').click();
      await $('[data-testid="tunnel-test-error"]').waitForDisplayed({ timeout: 15000 });
      expect(readBytesIfPresent(tunnelsPath)).toEqual(savedBytes);
      expect(readBytesIfPresent(connectionsPath)).toEqual(initialConnections);
      await $('[data-testid="tunnel-test-close"]').click();
      await $('[data-testid="tunnel-test-dialog"]').waitForDisplayed({
        reverse: true,
        timeout: 5000,
      });

      await $(`[data-testid="tunnel-edit-${createdTunnelId}"]`).click();
      await $('[data-testid="tunnel-edit-dialog"]').waitForDisplayed({ timeout: 5000 });
      await $('[data-testid="tunnel-edit-name"]').clearValue();
      const renamed = `${testName} edited`;
      await $('[data-testid="tunnel-edit-name"]').setValue(renamed);
      await $('[data-testid="new-conn-http-proxy-port"]').setValue('18443');
      expect(await $('[data-testid="new-conn-http-proxy-password"]').getAttribute('type')).toBe(
        'password',
      );
      expect(await browser.execute(() => document.body.innerText)).not.toContain(secret);
      await $('[data-testid="tunnel-edit-save"]').click();
      await $('[data-testid="tunnel-edit-dialog"]').waitForDisplayed({
        reverse: true,
        timeout: 10000,
      });

      saved = await invokeBackend<TunnelSummary[]>('get_tunnel_summaries');
      expect(saved).toHaveLength(1);
      expect(saved[0]?.name).toBe(renamed);
      const [edited] = readStoredTunnels(tunnelsPath);
      expect(edited?.id).toBe(createdTunnelId);
      expect(edited?.httpProxy?.port).toBe(18443);
      expect(edited?.httpProxy?.password).toBeDefined();
      expect(edited?.httpProxy?.password).not.toBe(secret);
      const editedBytes = fs.readFileSync(tunnelsPath);
      expect(editedBytes.includes(Buffer.from(secret))).toBe(false);
      expect(fs.statSync(tunnelsPath).mode & 0o777).toBe(0o600);
      const decryptedEdited = await invokeBackend<StoredTunnel | null>('get_tunnel', {
        id: createdTunnelId,
      });
      expect(decryptedEdited?.httpProxy?.password).toBe(secret);
      const bytesBeforeReference = fs.readFileSync(connectionsPath);

      const connections = await invokeBackend<ConnectionRecord[]>('get_connections');
      const source = connections.find((item) => item.id === 'conn_e2e_pg');
      if (!source) throw new Error('seeded PostgreSQL connection is missing');
      const safeSource = { ...source };
      delete safeSource.password;
      referenceConnectionId = `conn_tunnel_ref_${randomUUID().replaceAll('-', '')}`;
      const referenceName = `Tunnel reference ${randomUUID().slice(0, 8)}`;
      await invokeBackend<void>('save_connection', {
        config: {
          ...safeSource,
          id: referenceConnectionId,
          name: referenceName,
          tunnelId: createdTunnelId,
        },
      });

      const connectionsWithReference = fs.readFileSync(connectionsPath);
      expect(connectionsWithReference).not.toEqual(bytesBeforeReference);
      await $(`[data-testid="tunnel-delete-${createdTunnelId}"]`).click();
      await $('[data-testid="tunnel-delete-dialog"]').waitForDisplayed({ timeout: 5000 });
      const affectedSelector = '[data-testid="tunnel-delete-affected-item"]';
      await $(affectedSelector).waitForDisplayed({ timeout: 5000 });
      await browser.waitUntil(
        async () => (await $(affectedSelector).getText()).includes(referenceName),
        { timeout: 5000, timeoutMsg: 'delete review did not show the referencing connection' },
      );

      await $('[data-testid="tunnel-delete-cancel"]').click();
      await $('[data-testid="tunnel-delete-dialog"]').waitForDisplayed({
        reverse: true,
        timeout: 5000,
      });
      expect(readBytesIfPresent(tunnelsPath)).toEqual(editedBytes);
      expect(readBytesIfPresent(connectionsPath)).toEqual(connectionsWithReference);
      expect(
        (await invokeBackend<TunnelSummary[]>('get_tunnel_summaries')).map((item) => item.id),
      ).toContain(createdTunnelId);

      await $(`[data-testid="tunnel-delete-${createdTunnelId}"]`).click();
      await $('[data-testid="tunnel-delete-dialog"]').waitForDisplayed({ timeout: 5000 });
      await $(affectedSelector).waitForDisplayed({ timeout: 5000 });
      await $('[data-testid="tunnel-delete-confirm"]').click();
      await $('[data-testid="tunnel-delete-dialog"]').waitForDisplayed({
        reverse: true,
        timeout: 10000,
      });
      await browser.waitUntil(
        async () => {
          const summaries = await invokeBackend<TunnelSummary[]>('get_tunnel_summaries');
          return summaries.every((item) => item.id !== createdTunnelId);
        },
        { timeout: 10000, timeoutMsg: 'confirmed delete left the saved tunnel in the profile' },
      );
      const afterDelete = await invokeBackend<ConnectionRecord[]>('get_connections');
      expect(afterDelete.find((item) => item.id === referenceConnectionId)?.tunnelId).toBeFalsy();
      createdTunnelId = undefined;
    } finally {
      await browser.setWindowSize(originalWindowSize.width, originalWindowSize.height);
    }
  });

  it('creates and edits SSH Agent and WebSocket definitions in the shared settings editor', async () => {
    const tunnelsPath = path.join(profileRoot, 'tunnels.json');
    const connectionsPath = path.join(profileRoot, 'connections.json');
    const initialConnections = readBytesIfPresent(connectionsPath);
    const createdIds: string[] = [];

    try {
      await browser.setWindowSize(1440, 900);
      await $('[data-testid="settings-tunnels-section"]').waitForDisplayed({ timeout: 10000 });

      await $('[data-testid="tunnel-create"]').click();
      await $('[data-testid="tunnel-edit-dialog"]').waitForDisplayed({ timeout: 5000 });
      await $('[data-testid="tunnel-edit-name"]').setValue('Light SSH Agent fixture');
      await selectTunnelKind(t('settings.tunnels.kind.ssh'));
      await $('input[placeholder="ssh.example.com"]').setValue('127.0.0.1');
      await $('input[placeholder="root"]').setValue('fixture-user');
      await $('[data-testid="new-conn-ssh-auth-agent"]').click();
      await $('[data-testid="new-conn-ssh-auth-agent-hint"]').waitForDisplayed({ timeout: 5000 });
      await $('[data-testid="tunnel-edit-save"]').click();
      await $('[data-testid="tunnel-edit-dialog"]').waitForDisplayed({
        reverse: true,
        timeout: 10000,
      });

      let summaries = await invokeBackend<TunnelSummary[]>('get_tunnel_summaries');
      const ssh = summaries.find((item) => item.name === 'Light SSH Agent fixture');
      if (!ssh) throw new Error('SSH Agent editor did not save the definition');
      createdIds.push(ssh.id);
      const sshBeforeEdit = fs.readFileSync(tunnelsPath);
      const sshStored = readStoredTunnels(tunnelsPath).find((item) => item.id === ssh.id);
      expect(ssh.kind).toBe('ssh');
      expect(sshStored?.ssh).toMatchObject({
        host: '127.0.0.1',
        username: 'fixture-user',
        authMethod: 'agent',
      });
      expect(sshStored?.ssh?.password ?? undefined).toBeUndefined();

      await $(`[data-testid="tunnel-edit-${ssh.id}"]`).click();
      await $('[data-testid="tunnel-edit-dialog"]').waitForDisplayed({ timeout: 5000 });
      await $('input[placeholder="22"]').setValue('2222');
      await $('[data-testid="tunnel-edit-save"]').click();
      await $('[data-testid="tunnel-edit-dialog"]').waitForDisplayed({
        reverse: true,
        timeout: 10000,
      });
      const sshAfterEdit = readStoredTunnels(tunnelsPath).find((item) => item.id === ssh.id);
      expect(sshAfterEdit?.ssh).toMatchObject({
        host: '127.0.0.1',
        port: 2222,
        username: 'fixture-user',
        authMethod: 'agent',
      });
      expect(initialConnections).toEqual(readBytesIfPresent(connectionsPath));

      await $('[data-testid="tunnel-create"]').click();
      await $('[data-testid="tunnel-edit-dialog"]').waitForDisplayed({ timeout: 5000 });
      await $('[data-testid="tunnel-edit-name"]').setValue('Light WebSocket fixture');
      await selectTunnelKind(t('settings.tunnels.kind.websocket'));
      const token = `websocket-secret-${randomUUID()}`;
      await $('[data-testid="new-conn-ws-url"]').setValue('ws://127.0.0.1:9/fixture');
      await $('[data-testid="new-conn-ws-token"]').setValue(token);
      await $('[data-testid="new-conn-ws-timeout"]').setValue('12');
      await $('[data-testid="tunnel-edit-save"]').click();
      await $('[data-testid="tunnel-edit-dialog"]').waitForDisplayed({
        reverse: true,
        timeout: 10000,
      });

      summaries = await invokeBackend<TunnelSummary[]>('get_tunnel_summaries');
      const websocket = summaries.find((item) => item.name === 'Light WebSocket fixture');
      if (!websocket) throw new Error('WebSocket editor did not save the definition');
      createdIds.push(websocket.id);
      expect(websocket.kind).toBe('websocket');
      const websocketBeforeEdit = fs.readFileSync(tunnelsPath);
      const storedWebSocket = readStoredTunnels(tunnelsPath).find(
        (item) => item.id === websocket.id,
      );
      expect(storedWebSocket?.websocket?.authToken).toBeDefined();
      expect(storedWebSocket?.websocket?.authToken).not.toBe(token);
      expect(websocketBeforeEdit.includes(Buffer.from(token))).toBe(false);
      const decryptedWebSocket = await invokeBackend<StoredTunnel | null>('get_tunnel', {
        id: websocket.id,
      });
      expect(decryptedWebSocket?.websocket?.authToken).toBe(token);

      await $(`[data-testid="tunnel-edit-${websocket.id}"]`).click();
      await $('[data-testid="tunnel-edit-dialog"]').waitForDisplayed({ timeout: 5000 });
      await $('[data-testid="tunnel-edit-name"]').clearValue();
      await $('[data-testid="tunnel-edit-name"]').setValue('Light WebSocket edited');
      await $('[data-testid="new-conn-ws-timeout"]').setValue('18');
      expect(await $('[data-testid="new-conn-ws-token"]').getAttribute('type')).toBe('password');
      expect(await browser.execute(() => document.body.innerText)).not.toContain(token);
      await $('[data-testid="tunnel-edit-save"]').click();
      await $('[data-testid="tunnel-edit-dialog"]').waitForDisplayed({
        reverse: true,
        timeout: 10000,
      });
      const updatedWebSocket = readStoredTunnels(tunnelsPath).find(
        (item) => item.id === websocket.id,
      );
      expect(updatedWebSocket?.name).toBe('Light WebSocket edited');
      expect(updatedWebSocket?.websocket?.connectTimeoutSecs).toBe(18);
      expect(updatedWebSocket?.websocket?.authToken).not.toBe(token);
      expect(fs.readFileSync(tunnelsPath).includes(Buffer.from(token))).toBe(false);
      const decryptedUpdatedWebSocket = await invokeBackend<StoredTunnel | null>('get_tunnel', {
        id: websocket.id,
      });
      expect(decryptedUpdatedWebSocket?.websocket?.authToken).toBe(token);
      expect(initialConnections).toEqual(readBytesIfPresent(connectionsPath));

      for (const id of createdIds) {
        await $(`[data-testid="tunnel-delete-${id}"]`).click();
        await $('[data-testid="tunnel-delete-dialog"]').waitForDisplayed({ timeout: 5000 });
        await $('[data-testid="tunnel-delete-confirm"]').click();
        await $('[data-testid="tunnel-delete-dialog"]').waitForDisplayed({
          reverse: true,
          timeout: 10000,
        });
      }
      createdIds.length = 0;
      expect(await invokeBackend<TunnelSummary[]>('get_tunnel_summaries')).toHaveLength(0);
    } finally {
      for (const id of createdIds) {
        await invokeBackend('delete_tunnel', { id }).catch(() => undefined);
      }
    }
  });
});
