import { expect, browser, $, $$ } from '@wdio/globals';
import { invokeBackend, openSettingsInMainWindow } from '../helpers.js';

type HostSettings = {
  mcpServerEnabled: boolean;
  mcpHttpEnabled?: boolean;
  mcpHttpPort?: number;
  mcpDisabledTools: string[];
  mcpPermissionMode: 'read_only' | 'safe_write' | 'high_risk_write';
  mcpAllowedConnectionIds: string[];
  mcpAllowedDatabases: string[];
  mcpAllowedNamespaces: string[];
  theme: { mode?: string; packId?: string | null };
  language: string;
};

type McpStatus = { running: boolean; transport: string };
type McpHttpStatus = {
  running: boolean;
  enabled: boolean;
  configuredPort: number;
  port?: number | null;
  tokenConfigured: boolean;
  token?: string;
};

const stage = process.env.DATAZEN_MCP_SETTINGS_STAGE ?? 'write';
const themeMode: 'light' | 'dark' = process.env.E2E_THEME_MODE === 'dark' ? 'dark' : 'light';
const DATABASES = ['e2e_db_alpha', 'e2e_db_beta'];
const NAMESPACES = ['public', 'e2e_namespace'];

async function readSettings(): Promise<HostSettings> {
  return invokeBackend<HostSettings>('get_host_settings');
}

async function readStdioStatus(): Promise<McpStatus> {
  return invokeBackend<McpStatus>('mcp_get_status');
}

async function readHttpStatus(): Promise<McpHttpStatus> {
  return invokeBackend<McpHttpStatus>('mcp_http_status');
}

async function setEnglishSettings(): Promise<void> {
  const settings = await readSettings();
  await invokeBackend('save_host_settings', {
    settings: {
      ...settings,
      language: 'en',
      theme: { ...settings.theme, mode: themeMode, packId: null },
    },
  });
  const saved = await readSettings();
  expect(saved.language).toBe('en');
  expect(saved.theme.mode).toBe(themeMode);
}

async function assertLayout(viewport: [number, number]): Promise<void> {
  await browser.setWindowSize(viewport[0], viewport[1]);
  const metrics = await browser.execute(() => {
    const content = document.querySelector<HTMLElement>('[data-testid="settings-content"]');
    if (!content) throw new Error('Settings content is missing');
    return {
      clientWidth: content.clientWidth,
      clientHeight: content.clientHeight,
      scrollWidth: content.scrollWidth,
      scrollHeight: content.scrollHeight,
    };
  });
  expect(metrics.scrollWidth).toBeLessThanOrEqual(metrics.clientWidth);
  expect(metrics.scrollHeight).toBeGreaterThan(metrics.clientHeight);
}

async function waitForHostSettings(
  predicate: (settings: HostSettings) => boolean,
  message: string,
): Promise<void> {
  await browser.waitUntil(async () => predicate(await readSettings()), {
    timeout: 10000,
    timeoutMsg: message,
  });
}

describe(`Settings → MCP Server ${themeMode} (React/Tauri headless)`, () => {
  it(`checks the ${stage} stage against isolated host settings`, async () => {
    expect(['write', 'readback']).toContain(stage);
    if (stage === 'write') await setEnglishSettings();

    const snapshotDir = process.env.E2E_MCP_SETTINGS_SNAPSHOT_DIR;
    await browser.setWindowSize(960, 640);
    await openSettingsInMainWindow('mcpServer');
    const stdioToggle = await $('[data-testid="mcp-stdio-toggle"]');
    await stdioToggle.waitForDisplayed({ timeout: 10000 });
    await assertLayout([960, 640]);
    if (snapshotDir) {
      await browser.pause(250);
      await browser.saveScreenshot(`${snapshotDir}/react-mcp-server-${themeMode}-960x640.png`);
    }
    await assertLayout([640, 640]);
    if (snapshotDir) {
      await browser.pause(250);
      await browser.saveScreenshot(`${snapshotDir}/react-mcp-server-${themeMode}-640x640.png`);
    }

    const settings = await readSettings();
    const stdioStatus = await readStdioStatus();
    const httpStatus = await readHttpStatus();
    const httpEnabled = await browser.execute(() => {
      const toggle = document.querySelector<HTMLInputElement>('[data-testid="mcp-http-toggle"]');
      return toggle?.checked ?? true;
    });
    expect(settings.mcpServerEnabled).toBe(false);
    expect(settings.mcpHttpEnabled ?? false).toBe(false);
    expect(settings.mcpHttpPort ?? 0).toBe(0);
    expect(settings.mcpAllowedConnectionIds).toEqual([]);
    expect(stdioStatus).toMatchObject({ running: false, transport: 'none' });
    expect(httpStatus).toMatchObject({
      running: false,
      enabled: false,
      configuredPort: 0,
      tokenConfigured: stage === 'readback',
    });
    expect(httpStatus.token).toBeUndefined();
    expect(httpEnabled).toBe(false);
    const allowedConnectionChecks = await $$('input[data-testid^="mcp-allowlist-"]');
    for (const allowedConnection of allowedConnectionChecks) {
      expect(await allowedConnection.getProperty('checked')).toBe(false);
    }

    const toolNames = await invokeBackend<string[]>('mcp_list_all_tools');
    expect(toolNames).toContain('query');
    await browser.waitUntil(
      async () => {
        const switches = await $$('[data-testid^="mcp-tool-toggle-"]');
        return switches.length === toolNames.length;
      },
      { timeout: 10000, timeoutMsg: 'MCP tool list did not finish loading' },
    );

    if (stage === 'write') {
      const invalidPort = await $('[data-testid="mcp-http-port"]');
      await invalidPort.setValue('70000');
      await $('[data-testid="mcp-http-apply-port"]').click();
      const portError = await $('[data-testid="mcp-http-error"]');
      await portError.waitForDisplayed({ timeout: 5000 });
      expect(await portError.getText()).toContain('65535');
      expect((await readHttpStatus()).running).toBe(false);

      const httpToggle = await $('[data-testid="mcp-http-toggle"]');
      const httpPort = await $('[data-testid="mcp-http-port"]');
      await httpPort.setValue('0');
      await httpToggle.click();
      try {
        await browser.waitUntil(
          async () => {
            const next = await readHttpStatus();
            return next.enabled && next.running && (next.port ?? 0) > 0;
          },
          {
            timeout: 10000,
            timeoutMsg: 'MCP HTTP endpoint did not start on its isolated loopback port',
          },
        );
        const oneTimeToken = await $('[data-testid="mcp-http-token"]');
        await oneTimeToken.waitForDisplayed({ timeout: 5000 });
        expect((await oneTimeToken.getValue()).length).toBeGreaterThan(0);
      } finally {
        const currentHttp = await readHttpStatus();
        if (currentHttp.enabled || currentHttp.running) {
          await $('[data-testid="mcp-http-toggle"]').click();
        }
      }
      await browser.waitUntil(
        async () => {
          const next = await readHttpStatus();
          return !next.enabled && !next.running;
        },
        {
          timeout: 10000,
          timeoutMsg: 'MCP HTTP endpoint did not stop cleanly',
        },
      );

      const databaseScope = await $('[data-testid="mcp-database-scope"]');
      await databaseScope.setValue(`${DATABASES[0]}, ${DATABASES[1]}\n${DATABASES[0]}`);
      const namespaceScope = await $('[data-testid="mcp-namespace-scope"]');
      await namespaceScope.setValue(`${NAMESPACES[0]}, ${NAMESPACES[1]}\n${NAMESPACES[0]}`);
      const saveScope = await $('[data-testid="mcp-scope-save"]');
      await saveScope.scrollIntoView();
      await saveScope.click();
      await waitForHostSettings(
        (next) =>
          next.mcpAllowedDatabases.join('|') === DATABASES.join('|') &&
          next.mcpAllowedNamespaces.join('|') === NAMESPACES.join('|'),
        'MCP database and namespace scopes did not persist',
      );

      const readOnly = await $('input[name="mcp-permission-mode"][value="read_only"]');
      await readOnly.scrollIntoView();
      await readOnly.click();
      await waitForHostSettings(
        (next) => next.mcpPermissionMode === 'read_only',
        'MCP read-only permission mode did not persist',
      );

      const queryToggle = await $('[data-testid="mcp-tool-toggle-query"]');
      await queryToggle.scrollIntoView();
      expect(await queryToggle.getAttribute('aria-checked')).toBe('true');
      await queryToggle.click();
      await waitForHostSettings(
        (next) => next.mcpDisabledTools.includes('query'),
        'Disabled MCP tool did not persist',
      );

      await (await $('[data-testid="mcp-stdio-toggle"]')).scrollIntoView();
      await (await $('[data-testid="mcp-stdio-toggle"]')).click();
      await browser.waitUntil(
        async () => {
          const nextSettings = await readSettings();
          const nextStatus = await readStdioStatus();
          return nextSettings.mcpServerEnabled && nextStatus.running;
        },
        {
          timeout: 10000,
          timeoutMsg: 'Embedded stdio MCP did not enter running state',
        },
      );
      expect((await readStdioStatus()).transport).toBe('stdio');

      await (await $('[data-testid="mcp-stdio-toggle"]')).click();
      await browser.waitUntil(
        async () => {
          const nextSettings = await readSettings();
          const nextStatus = await readStdioStatus();
          return !nextSettings.mcpServerEnabled && !nextStatus.running;
        },
        {
          timeout: 10000,
          timeoutMsg: 'Embedded stdio MCP did not stop cleanly',
        },
      );
    } else {
      expect(settings).toMatchObject({
        theme: { mode: themeMode, packId: null },
        mcpServerEnabled: false,
        mcpHttpEnabled: false,
        mcpHttpPort: 0,
        mcpPermissionMode: 'read_only',
        mcpAllowedConnectionIds: [],
        mcpAllowedDatabases: DATABASES,
        mcpAllowedNamespaces: NAMESPACES,
        mcpDisabledTools: ['query'],
      });
      expect(await (await $('[data-testid="mcp-database-scope"]')).getValue()).toBe(
        DATABASES.join(', '),
      );
      expect(await (await $('[data-testid="mcp-namespace-scope"]')).getValue()).toBe(
        NAMESPACES.join(', '),
      );
      expect(
        await (await $('[data-testid="mcp-tool-toggle-query"]')).getAttribute('aria-checked'),
      ).toBe('false');
      expect(await (await $('[data-testid="mcp-stdio-toggle"]')).getAttribute('aria-checked')).toBe(
        'false',
      );
    }
  });
});
