/**
 * Tunnel form + optional live tunnel Test Connection journey.
 *
 * Always exercises the connection dialog tunnel UI (SSH / HTTP proxy / WebSocket).
 * When the corresponding E2E_* env vars from e2e/.env are set, also runs a real
 * "Test Connection" through that tunnel against the configured DB.
 */
import { expect, browser, $ } from '@wdio/globals';
import { randomUUID } from 'node:crypto';
import {
  captureJourneyStep,
  closeExtraWindows,
  closeNewConnectionDialogFromUi,
  expandNewConnectionAdvanced,
  invokeBackend,
  openConnectionsWorkspace,
  openSettingsInMainWindow,
  openNewConnectionDialogFromUi,
  selectDzOptionInWrap,
  clickNewConnectionTest,
} from '../../helpers.js';
import { t } from '../../i18n.js';
import {
  fillPostgresConnectionForm,
  waitForConnectionTestResult,
} from './connectionJourneyHelpers.js';

const SSH_HOST = process.env.E2E_SSH_HOST || '';
const SSH_PORT = process.env.E2E_SSH_PORT || '';
const HTTP_PROXY_HOST = process.env.E2E_HTTP_PROXY_HOST || '';
const WS_URL = process.env.E2E_WS_TUNNEL_URL || '';

const TUNNEL_DB = {
  host: process.env.E2E_TUNNEL_DB_HOST || process.env.E2E_PG_HOST || '127.0.0.1',
  port: process.env.E2E_TUNNEL_DB_PORT || process.env.E2E_PG_PORT || '5432',
  database: process.env.E2E_TUNNEL_DB_NAME || process.env.E2E_PG_DB || 'postgres',
  username: process.env.E2E_TUNNEL_DB_USER || process.env.E2E_PG_USER || 'postgres',
  password: process.env.E2E_TUNNEL_DB_PASSWORD || process.env.E2E_PG_PASSWORD || '',
};

async function expandTunnelSection(): Promise<void> {
  await expandNewConnectionAdvanced();
  const toggle = await $('[data-testid="new-conn-tunnel-toggle"]');
  await toggle.waitForDisplayed({ timeout: 8000 });
  const expanded = await toggle.getAttribute('aria-expanded').catch(() => null);
  if (expanded !== 'true') {
    await toggle.click();
    await browser.pause(300);
  }
  // Tunnel source is the master control and defaults to "none": the inline
  // kind/fields only exist once the user starts a new tunnel configuration.
  await $('[data-testid="new-conn-tunnel-source"]').waitForDisplayed({ timeout: 8000 });
  await selectDzOptionInWrap('new-conn-tunnel-source', t('newConn.savedTunnelNone'));
  await $('[data-testid="new-conn-tunnel-kind"]').waitForDisplayed({ timeout: 8000 });
}

async function selectTunnelKind(optionKey: string): Promise<void> {
  await expandTunnelSection();
  await selectDzOptionInWrap('new-conn-tunnel-kind', t(optionKey as Parameters<typeof t>[0]));
  await browser.pause(250);
}

async function fillHttpProxyFromEnv(): Promise<void> {
  const host = await $('[data-testid="new-conn-http-proxy-host"]');
  await host.waitForDisplayed({ timeout: 5000 });
  await host.clearValue();
  await host.setValue(HTTP_PROXY_HOST);
  const port = await $('[data-testid="new-conn-http-proxy-port"]');
  await port.clearValue();
  await port.setValue(process.env.E2E_HTTP_PROXY_PORT || '8080');
  const user = process.env.E2E_HTTP_PROXY_USER || '';
  if (user) {
    const u = await $('[data-testid="new-conn-http-proxy-username"]');
    await u.clearValue();
    await u.setValue(user);
  }
  const pw = process.env.E2E_HTTP_PROXY_PASSWORD || '';
  if (pw) {
    const p = await $('[data-testid="new-conn-http-proxy-password"]');
    await p.clearValue();
    await p.setValue(pw);
  }
}

async function fillWebSocketFromEnv(): Promise<void> {
  const url = await $('[data-testid="new-conn-ws-url"]');
  await url.waitForDisplayed({ timeout: 5000 });
  await url.clearValue();
  await url.setValue(WS_URL);
  const token = process.env.E2E_WS_TUNNEL_TOKEN || '';
  if (token) {
    const tok = await $('[data-testid="new-conn-ws-token"]');
    await tok.clearValue();
    await tok.setValue(token);
  }
}

async function fillSshFromEnv(): Promise<void> {
  const hostInput = await $('input[placeholder="ssh.example.com"]');
  await hostInput.waitForDisplayed({ timeout: 5000 });
  await hostInput.clearValue();
  await hostInput.setValue(SSH_HOST);

  if (SSH_PORT) {
    const portInput = await $('input[placeholder="22"]');
    await portInput.clearValue();
    await portInput.setValue(SSH_PORT);
  }

  const userInput = await $('input[placeholder="root"]');
  if (await userInput.isExisting()) {
    await userInput.clearValue();
    await userInput.setValue(process.env.E2E_SSH_USER || '');
  }

  const privateKeyPath = process.env.E2E_SSH_PRIVATE_KEY || '';
  if (privateKeyPath) {
    await $('[data-testid="new-conn-ssh-auth-private_key"]').click();
    const keyPathInput = await $('input[placeholder="~/.ssh/id_rsa"]');
    await keyPathInput.waitForDisplayed({ timeout: 5000 });
    await keyPathInput.setValue(privateKeyPath);
    const passphrase = process.env.E2E_SSH_KEY_PASSPHRASE || '';
    if (passphrase) {
      const passwordInputs = await $('[data-testid="new-connection-dialog"]').$$(
        'input[type="password"]',
      );
      const passphraseInput = passwordInputs[passwordInputs.length - 1];
      if (!passphraseInput) throw new Error('SSH key passphrase input was not rendered');
      await passphraseInput.setValue(passphrase);
    }
  }

  if (process.env.E2E_SSH_PASSWORD) {
    const pw = await $('[data-testid="new-connection-dialog"] input[type="password"]');
    if (await pw.isExisting()) {
      await pw.clearValue();
      await pw.setValue(process.env.E2E_SSH_PASSWORD);
    }
  }
}

describe('隧道连接完整用户旅程 (TUNNEL-CONNECTION-JOURNEY)', () => {
  let mainWindow: string;

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    await openConnectionsWorkspace(mainWindow);
  });

  afterEach(async () => {
    await closeNewConnectionDialogFromUi();
    await closeExtraWindows(mainWindow);
  });

  it('完整旅程：切换隧道类型 → 条件字段显示 → 切换无误', async () => {
    await openNewConnectionDialogFromUi();
    await fillPostgresConnectionForm(`E2E Tunnel UI ${Date.now().toString(36)}`, TUNNEL_DB);
    await expandTunnelSection();
    await captureJourneyStep('tunnel-section-open');

    await selectTunnelKind('newConn.tunnelHttpProxy');
    await expect(await $('[data-testid="new-conn-http-proxy-fields"]')).toBeDisplayed();
    await captureJourneyStep('tunnel-http-proxy-fields');

    await selectTunnelKind('newConn.tunnelWebSocket');
    await expect(await $('[data-testid="new-conn-ws-fields"]')).toBeDisplayed();
    await expect(await $('[data-testid="new-conn-http-proxy-fields"]')).not.toBeDisplayed();
    const wsLayout = await browser.execute(() => {
      const selectors = [
        'new-conn-ws-url',
        'new-conn-ws-mode',
        'new-conn-ws-timeout',
        'new-conn-ws-token',
      ];
      return selectors.map((testId) => {
        const element = document.querySelector(`[data-testid="${testId}"]`);
        if (!element) return null;
        const rect = element.getBoundingClientRect();
        return { x: rect.x, y: rect.y, right: rect.right, height: rect.height };
      });
    });
    console.info(`[r05-tunnel-websocket-layout] ${JSON.stringify(wsLayout)}`);
    expect(wsLayout).toHaveLength(4);
    expect(wsLayout.every((rect) => rect !== null)).toBe(true);
    expect(Math.abs((wsLayout[1]?.y ?? 0) - (wsLayout[2]?.y ?? 0))).toBeLessThan(3);
    expect((wsLayout[1]?.x ?? 0) < (wsLayout[2]?.x ?? 0)).toBe(true);
    expect(wsLayout[0]?.x ?? 0).toBe(wsLayout[3]?.x ?? 0);
    expect(wsLayout[0]?.right ?? 0).toBe(wsLayout[3]?.right ?? 0);
    expect(wsLayout[0]?.height).toBe(40);
    expect(wsLayout[1]?.height).toBe(36);
    expect(wsLayout[2]?.height).toBe(40);
    expect(wsLayout[3]?.height).toBe(40);
    await captureJourneyStep('tunnel-websocket-fields');

    await selectTunnelKind('newConn.tunnelSsh');
    await expect(await $('[data-testid="new-conn-http-proxy-fields"]')).not.toBeDisplayed();
    await expect(await $('[data-testid="new-conn-ws-fields"]')).not.toBeDisplayed();
    await captureJourneyStep('tunnel-ssh-fields');

    // Back to "no tunnel" — that is a tunnel *source*, not an inline kind: the
    // inline kinds are ssh / httpProxy / websocket only.
    await selectDzOptionInWrap('new-conn-tunnel-source', t('newConn.tunnelNone'));
    await expect(await $('[data-testid="new-conn-tunnel-kind"]')).not.toBeDisplayed();
    await captureJourneyStep('tunnel-none');
  });

  it('HTTP 代理内联字段：960×640 下保持两列顺序且没有横向溢出', async () => {
    await openNewConnectionDialogFromUi();
    await fillPostgresConnectionForm(`E2E Tunnel layout ${Date.now().toString(36)}`, TUNNEL_DB);
    await selectTunnelKind('newConn.tunnelHttpProxy');

    const layout = await browser.execute(() => {
      const dialog = document.querySelector('[data-testid="new-connection-dialog"]');
      const fields = [
        'new-conn-http-proxy-host',
        'new-conn-http-proxy-port',
        'new-conn-http-proxy-scheme',
        'new-conn-http-proxy-timeout',
        'new-conn-http-proxy-username',
        'new-conn-http-proxy-password',
      ];
      if (!dialog) return null;
      const bounds = fields.map((testId) => {
        const element = document.querySelector(`[data-testid="${testId}"]`);
        if (!element) return null;
        const rect = element.getBoundingClientRect();
        return { x: rect.x, y: rect.y, right: rect.right, height: rect.height };
      });
      const panel = dialog.getBoundingClientRect();
      return { panel: { x: panel.x, right: panel.right }, bounds };
    });

    expect(layout).not.toBeNull();
    console.info(`[r05-tunnel-http-layout] ${JSON.stringify(layout)}`);
    const bounds = layout?.bounds ?? [];
    expect(bounds).toHaveLength(6);
    expect(bounds.every((rect) => rect !== null)).toBe(true);
    const rows = [bounds.slice(0, 2), bounds.slice(2, 4), bounds.slice(4, 6)];
    for (const row of rows) {
      const [left, right] = row;
      expect(Math.abs((left?.y ?? 0) - (right?.y ?? 0))).toBeLessThan(3);
      expect((left?.x ?? 0) < (right?.x ?? 0)).toBe(true);
    }
    expect((bounds[0]?.y ?? 0) < (bounds[2]?.y ?? 0)).toBe(true);
    expect((bounds[2]?.y ?? 0) < (bounds[4]?.y ?? 0)).toBe(true);
    expect(
      bounds.every(
        (rect) =>
          rect !== null &&
          rect.x >= (layout?.panel.x ?? 0) &&
          rect.right <= (layout?.panel.right ?? 0),
      ),
    ).toBe(true);
    await captureJourneyStep('tunnel-http-proxy-layout-960');
  });

  it('HTTP 代理：必填缺失时测试连接不崩溃', async () => {
    await openNewConnectionDialogFromUi();
    await fillPostgresConnectionForm(`E2E Tunnel HTTP empty ${Date.now().toString(36)}`, TUNNEL_DB);
    await selectTunnelKind('newConn.tunnelHttpProxy');
    await clickNewConnectionTest();
    await browser.pause(1500);
    await expect(await $('[data-testid="new-conn-test-connection"]')).toBeDisplayed();
    await expect(await $('[data-testid="new-conn-http-proxy-fields"]')).toBeDisplayed();
  });

  it('SSH 预设：取消后保留草稿，确认后绑定新预设', async () => {
    const name = `Isolated SSH preset ${Date.now().toString(36)}`;
    const list = () => invokeBackend<Array<{ id: string; name: string }>>('get_tunnels');
    const saveAs = '[data-testid="new-conn-tunnel-save-as"]';
    const confirm = '[data-testid="save-tunnel-confirm"]';
    await openNewConnectionDialogFromUi();
    await fillPostgresConnectionForm('SSH preset profile', TUNNEL_DB);
    await selectTunnelKind('newConn.tunnelSsh');
    const toggle = await $('[data-testid="new-conn-ssh-tunnel-checkbox"]');
    if ((await toggle.isExisting()) && (await toggle.getAttribute('aria-checked')) === 'false') {
      await toggle.click();
    }
    const sshLayout = await browser.execute(() => {
      const selectors = [
        'input[placeholder="ssh.example.com"]',
        'input[placeholder="22"]',
        'input[placeholder="root"]',
      ];
      return selectors.map((selector) => {
        const element = document.querySelector(selector);
        if (!element) return null;
        const rect = element.getBoundingClientRect();
        return { x: rect.x, y: rect.y, right: rect.right, height: rect.height };
      });
    });
    console.info(`[r05-tunnel-ssh-layout] ${JSON.stringify(sshLayout)}`);
    expect(sshLayout).toHaveLength(3);
    expect(sshLayout.every((rect) => rect !== null)).toBe(true);
    expect(Math.abs((sshLayout[0]?.y ?? 0) - (sshLayout[1]?.y ?? 0))).toBeLessThan(3);
    expect((sshLayout[0]?.x ?? 0) < (sshLayout[1]?.x ?? 0)).toBe(true);
    expect((sshLayout[2]?.y ?? 0) > (sshLayout[0]?.y ?? 0)).toBe(true);
    expect(sshLayout.every((rect) => rect?.height === 40)).toBe(true);
    await $('input[placeholder="ssh.example.com"]').setValue('127.0.0.1');
    await $('input[placeholder="root"]').setValue('ssh-fixture');
    await $('[data-testid="new-conn-ssh-auth-private_key"]').click();
    const keyPath = await $('input[placeholder="~/.ssh/id_rsa"]');
    await keyPath.waitForDisplayed();
    const keyRect = await browser.execute(() => {
      const element = document.querySelector('input[placeholder="~/.ssh/id_rsa"]');
      if (!element) return null;
      const rect = element.getBoundingClientRect();
      return { x: rect.x, right: rect.right, height: rect.height };
    });
    console.info(`[r05-tunnel-ssh-key-path-layout] ${JSON.stringify(keyRect)}`);
    expect(keyRect).not.toBeNull();
    expect(keyRect?.height).toBe(40);
    expect(keyRect?.x).toBeGreaterThan(290);
    expect(keyRect?.right).toBeLessThan(900);
    await $('[data-testid="new-conn-ssh-auth-agent"]').click();

    async function namePreset() {
      await $(saveAs).click();
      await $(confirm).waitForDisplayed();
      const layout = await browser.execute(() => {
        const input = document.querySelector('[data-testid="save-tunnel-name"]');
        const panel = input?.closest('[role="dialog"]')?.getBoundingClientRect();
        const cancel = document
          .querySelector('[data-testid="save-tunnel-cancel"]')
          ?.getBoundingClientRect();
        const confirm = document
          .querySelector('[data-testid="save-tunnel-confirm"]')
          ?.getBoundingClientRect();
        if (!panel || !cancel || !confirm || !input) return null;
        return {
          horizontalOffset: Math.abs(panel.x + panel.width / 2 - window.innerWidth / 2),
          verticalOffset: Math.abs(panel.y + panel.height / 2 - window.innerHeight / 2),
          fieldBeforeFooter: input.getBoundingClientRect().bottom < cancel.top,
          cancelBeforeConfirm: cancel.right < confirm.left,
          inputHeight: input.getBoundingClientRect().height,
          confirmHeight: confirm.height,
        };
      });
      expect(layout).not.toBeNull();
      expect(layout?.horizontalOffset).toBeLessThan(3);
      expect(layout?.verticalOffset).toBeLessThan(3);
      expect(layout?.fieldBeforeFooter).toBe(true);
      expect(layout?.cancelBeforeConfirm).toBe(true);
      expect(layout?.inputHeight).toBe(40);
      expect(layout?.confirmHeight).toBe(36);
      await captureJourneyStep(`ssh-preset-${process.env.E2E_THEME_MODE || 'default'}`, 250, true);
      await $('[data-testid="save-tunnel-name"]').setValue(name);
    }

    try {
      await namePreset();
      await $('[data-testid="save-tunnel-cancel"]').click();
      await $(confirm).waitForExist({ reverse: true });
      expect((await list()).some((preset) => preset.name === name)).toBe(false);
      expect(await $('input[placeholder="root"]').getValue()).toBe('ssh-fixture');

      await namePreset();
      await $(confirm).click();
      await $(confirm).waitForExist({ reverse: true });
      await $('[data-testid="new-conn-saved-tunnel-summary"]').waitForDisplayed();
      expect((await list()).filter((preset) => preset.name === name)).toHaveLength(1);
    } finally {
      await closeNewConnectionDialogFromUi();
      const created = (await list()).find((preset) => preset.name === name);
      if (created) await invokeBackend('delete_tunnel', { id: created.id });
    }
  });

  function settingsProbeTest(
    label: string,
    definition: (valid: boolean) => Record<string, unknown>,
  ) {
    it(label, async () => {
      const presets = [randomUUID(), randomUUID()];
      const result = '[data-testid="tunnel-test-success"]';
      const run = '[data-testid="tunnel-test-run"]';
      const openProbe = async (id: string) => {
        await $(`[data-testid="tunnel-test-${id}"]`).click();
        await $(run).waitForDisplayed();
        await $('[data-testid="tunnel-test-host"]').setValue('127.0.0.1');
        await $('[data-testid="tunnel-test-port"]').setValue(TUNNEL_DB.port);
      };

      try {
        for (const [index, id] of presets.entries()) {
          await invokeBackend('save_tunnel', {
            tunnel: {
              id,
              name: `Isolated tunnel ${index + 1}`,
              ...definition(index === 0),
            },
          });
        }
        await openSettingsInMainWindow('tunnels');
        await $('[data-testid="settings-tunnels-section"]').waitForDisplayed();

        await openProbe(presets[0]);
        await $('[data-testid="tunnel-test-close"]').click();
        await $(run).waitForExist({ reverse: true });
        await openProbe(presets[0]);
        await $(run).click();
        await $(result).waitForDisplayed();
        await $('[data-testid="tunnel-test-close"]').click();

        await openProbe(presets[1]);
        await $(run).click();
        await $('[data-testid="tunnel-test-error"]').waitForDisplayed();
        expect(await $(result).isDisplayed()).toBe(false);
        await $('[data-testid="tunnel-test-close"]').click();

        await $(`[data-testid="tunnel-copy-${presets[0]}"]`).click();
        await browser.waitUntil(async () => {
          const rows = await invokeBackend<Array<{ id: string; name: string }>>('get_tunnels');
          const copy = rows.find(
            (row) =>
              !presets.includes(row.id) &&
              row.name === `Isolated tunnel 1${t('settings.tunnels.copySuffix')}`,
          );
          if (!copy) return false;
          presets.push(copy.id);
          return true;
        });
        await openProbe(presets[2]);
        await $(run).click();
        await $(result).waitForDisplayed();
        await $('[data-testid="tunnel-test-close"]').click();

        const deleteButton = `[data-testid="tunnel-delete-${presets[0]}"]`;
        await $(deleteButton).click();
        await $('[data-testid="tunnel-delete-confirm"]').click();
        await $(deleteButton).waitForExist({ reverse: true });
      } finally {
        const remaining = await invokeBackend<Array<{ id: string }>>('get_tunnels');
        for (const id of presets) {
          if (remaining.some((preset) => preset.id === id)) {
            await invokeBackend('delete_tunnel', { id });
          }
        }
        await browser.url('tauri://localhost');
        await openConnectionsWorkspace(mainWindow);
      }
    });
  }

  if (process.env.E2E_HTTP_SETTINGS_PROXY_PORT) {
    settingsProbeTest('HTTP CONNECT 设置页：取消、认证成功与拒绝、移除', (valid) => ({
      kind: 'httpProxy',
      httpProxy: {
        enabled: true,
        host: '127.0.0.1',
        port: Number(process.env.E2E_HTTP_SETTINGS_PROXY_PORT),
        scheme: 'http',
        username: 'fixture',
        password: valid ? 'disposable-proxy-only-password' : 'rejected-fixture',
        connectTimeoutSecs: 3,
      },
    }));
  }

  if (WS_URL && process.env.E2E_WS_TUNNEL_TOKEN) {
    settingsProbeTest('WebSocket 设置页：取消、认证成功与拒绝、移除', (valid) => ({
      kind: 'websocket',
      websocket: {
        enabled: true,
        url: WS_URL,
        mode: 'datazen_v1',
        connectTimeoutSecs: 3,
        authToken: valid ? process.env.E2E_WS_TUNNEL_TOKEN : 'rejected-fixture',
      },
    }));
  }

  (HTTP_PROXY_HOST ? it : it.skip)(
    '可选：经 HTTP CONNECT 代理测试连接（需 E2E_HTTP_PROXY_*）',
    async () => {
      await openNewConnectionDialogFromUi();
      await fillPostgresConnectionForm(
        `E2E Tunnel HTTP live ${Date.now().toString(36)}`,
        TUNNEL_DB,
      );
      await selectTunnelKind('newConn.tunnelHttpProxy');
      await fillHttpProxyFromEnv();
      await captureJourneyStep('tunnel-http-proxy-filled');
      await clickNewConnectionTest();
      await waitForConnectionTestResult('success', 60000);
      await captureJourneyStep('tunnel-http-proxy-test-ok');
    },
  );

  (WS_URL ? it : it.skip)('可选：经 WebSocket 隧道测试连接（需 E2E_WS_TUNNEL_*）', async () => {
    await openNewConnectionDialogFromUi();
    await fillPostgresConnectionForm(`E2E Tunnel WS live ${Date.now().toString(36)}`, TUNNEL_DB);
    await selectTunnelKind('newConn.tunnelWebSocket');
    await fillWebSocketFromEnv();
    await captureJourneyStep('tunnel-ws-filled');
    await clickNewConnectionTest();
    await waitForConnectionTestResult('success', 60000);
    await captureJourneyStep('tunnel-ws-test-ok');
  });

  (SSH_HOST ? it : it.skip)('可选：经 SSH 隧道测试连接（需 E2E_SSH_*）', async () => {
    await openNewConnectionDialogFromUi();
    await fillPostgresConnectionForm(`E2E Tunnel SSH live ${Date.now().toString(36)}`, TUNNEL_DB);
    await selectTunnelKind('newConn.tunnelSsh');
    await fillSshFromEnv();
    await captureJourneyStep('tunnel-ssh-filled');
    await clickNewConnectionTest();
    await waitForConnectionTestResult('success', 90000);
    await captureJourneyStep('tunnel-ssh-test-ok');
  });
});
