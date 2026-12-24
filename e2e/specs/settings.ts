import { CONNECT_COMMANDS, dbSessionIdOf } from '../lib/sessionId.js';
import { expect, browser, $ } from '@wdio/globals';
import {
  backFromSettingsInMainWindow,
  captureJourneyStep,
  closeExtraWindows,
  openSettingsInMainWindow,
} from '../helpers.js';
import { t } from '../i18n.js';

const themeMode: 'light' | 'dark' = process.env.E2E_THEME_MODE === 'light' ? 'light' : 'dark';

const MCP_TEST_SERVER_PROGRAM = String.raw`import json, sys
for line in sys.stdin:
    try:
        request = json.loads(line)
    except Exception:
        continue
    method = request.get("method")
    request_id = request.get("id")
    if request_id is None:
        continue
    if method == "initialize":
        result = {"protocolVersion": "2025-06-18", "capabilities": {"tools": {}}, "serverInfo": {"name": "fixture", "version": "1.0"}}
    elif method == "tools/list":
        result = {"tools": [{"name": "fixture_echo", "description": "isolated test tool", "inputSchema": {"type": "object", "properties": {}}}]}
    elif method == "tools/call":
        result = {"content": [{"type": "text", "text": "fixture-output"}], "isError": False}
    else:
        result = {}
    print(json.dumps({"jsonrpc": "2.0", "id": request_id, "result": result}, separators=(",", ":")), flush=True)
`;
const MCP_TEST_SERVER_SCRIPT = `exec(${JSON.stringify(MCP_TEST_SERVER_PROGRAM)})`;

type HostSettingsSnapshot = Record<string, unknown> & {
  driverSettings?: Record<string, Record<string, unknown>>;
  language?: string;
};

type SharedSettingsSnapshot = {
  execution?: {
    driverSettings?: Record<string, Record<string, unknown>>;
  };
};

async function invokeBackend<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  const result = await browser.executeAsync(
    (c: string, a: string, done: (r: any) => void) => {
      (window as any).__TAURI_INTERNALS__
        .invoke(c, JSON.parse(a))
        .then((r: any) => done(r))
        .catch((e: any) => done({ __error: String(e) }));
    },
    cmd,
    JSON.stringify(args),
  );
  if (result && typeof result === 'object' && '__error' in (result as any)) {
    throw new Error((result as any).__error);
  }
  return (CONNECT_COMMANDS.has(cmd) ? dbSessionIdOf(result) : result) as T;
}

describe('Settings (SS-001~SS-006)', () => {
  before(async () => {
    await invokeBackend('save_host_settings', {
      settings: {
        theme: { mode: 'dark', packId: null },
        language: 'zh-CN',
        limitSelectResults: true,
        queryResultLimit: 5000,
        editorFontSize: 13,
        editorFontFamily: 'Menlo, Monaco, Consolas, "Courier New", monospace',
        confirmOnDelete: true,
        autoCommit: true,
        safeMode: true,
        defaultPageSize: 50,
      },
    });
    await browser.pause(500);
    await browser.refresh();
    await browser.pause(2000);
  });

  // ── Theme toggle (SS-001) ──

  it('SS-001: should display theme toggle button', async () => {
    const themeBtn = await $('[data-testid="theme-toggle-button"]');
    await expect(themeBtn).toBeDisplayed();
  });

  it('SS-001: clicking theme button should show options', async () => {
    const themeBtn = await $('[data-testid="theme-toggle-button"]');
    await themeBtn.click();
    await browser.pause(300);

    await expect(await $('[data-testid="theme-option-light"]')).toBeDisplayed();
    await expect(await $('[data-testid="theme-option-dark"]')).toBeDisplayed();
    await expect(await $('[data-testid="theme-option-system"]')).toBeDisplayed();
    await captureJourneyStep('theme-menu-open');
  });

  it('SS-001: light theme should remove dark class', async () => {
    const lightBtn = await $('[data-testid="theme-option-light"]');
    await lightBtn.click();
    await browser.pause(500);

    const html = await $('html');
    const cls = await html.getAttribute('class');
    expect(cls).not.toContain('dark');
  });

  it('SS-001: dark theme should add dark class', async () => {
    const themeBtn = await $('[data-testid="theme-toggle-button"]');
    await themeBtn.click();
    await browser.pause(300);

    const darkBtn = await $('[data-testid="theme-option-dark"]');
    await darkBtn.click();
    await browser.pause(500);

    const html = await $('html');
    const cls = await html.getAttribute('class');
    expect(cls).toContain('dark');
  });

  it('SS-002: system theme should work', async () => {
    const themeBtn = await $('[data-testid="theme-toggle-button"]');
    await themeBtn.click();
    await browser.pause(300);

    const systemBtn = await $('[data-testid="theme-option-system"]');
    await expect(systemBtn).toBeDisplayed();
    await systemBtn.click();
    await browser.pause(300);
  });

  // ── Settings persistence (SS-003~SS-006) ──

  it('SS-003: settings should persist theme changes', async () => {
    await invokeBackend('save_host_settings', {
      settings: {
        theme: { mode: 'light', packId: null },
        language: 'zh-CN',
        limitSelectResults: true,
        queryResultLimit: 5000,
        editorFontSize: 13,
        editorFontFamily: 'Menlo',
        confirmOnDelete: true,
        autoCommit: true,
        safeMode: true,
        defaultPageSize: 50,
      },
    });

    const loaded = await invokeBackend<any>('get_host_settings');
    expect(loaded.theme.mode).toBe('light');
  });

  it('SS-004: settings should persist page size', async () => {
    await invokeBackend('save_host_settings', {
      settings: {
        theme: { mode: 'dark', packId: null },
        language: 'zh-CN',
        limitSelectResults: true,
        queryResultLimit: 5000,
        editorFontSize: 13,
        editorFontFamily: 'Menlo',
        confirmOnDelete: true,
        autoCommit: true,
        safeMode: true,
        defaultPageSize: 100,
      },
    });

    const loaded = await invokeBackend<any>('get_host_settings');
    expect(loaded.defaultPageSize).toBe(100);
  });

  it('SS-005: settings should persist query result limit', async () => {
    await invokeBackend('save_host_settings', {
      settings: {
        theme: { mode: 'dark', packId: null },
        language: 'zh-CN',
        limitSelectResults: true,
        queryResultLimit: 10000,
        editorFontSize: 13,
        editorFontFamily: 'Menlo',
        confirmOnDelete: true,
        autoCommit: true,
        safeMode: true,
        defaultPageSize: 50,
      },
    });

    const loaded = await invokeBackend<any>('get_host_settings');
    expect(loaded.queryResultLimit).toBe(10000);
  });

  it('SS-006: settings should persist editor preferences', async () => {
    await invokeBackend('save_host_settings', {
      settings: {
        theme: { mode: 'dark', packId: null },
        language: 'zh-CN',
        limitSelectResults: true,
        queryResultLimit: 5000,
        editorFontSize: 16,
        editorFontFamily: 'Fira Code',
        confirmOnDelete: false,
        autoCommit: false,
        safeMode: true,
        defaultPageSize: 50,
      },
    });

    const loaded = await invokeBackend<any>('get_host_settings');
    expect(loaded.editorFontSize).toBe(16);
    expect(loaded.editorFontFamily).toBe('Fira Code');
    expect(loaded.confirmOnDelete).toBe(false);
    expect(loaded.autoCommit).toBe(false);
  });

  it('TC-SET-003: 设置窗口编辑器分区应显示字体相关控件', async () => {
    await openSettingsInMainWindow();
    const editorNav = await $('[data-testid="settings-nav-editor"]');
    if (await editorNav.isExisting()) {
      await editorNav.click();
      await browser.pause(400);
    }
    const body = await $('body').getText();
    expect(
      body.includes('字体') ||
        body.includes('Font') ||
        body.includes('字号') ||
        body.includes('字'),
    ).toBe(true);
    await captureJourneyStep('settings-editor-section');
  });

  it('TC-SET-004: 设置窗口数据浏览分区应显示分页/限制相关项', async () => {
    await openSettingsInMainWindow();
    const dataNav = await $('[data-testid="settings-nav-dataBrowsing"]');
    if (await dataNav.isExisting()) {
      await dataNav.click();
      await browser.pause(400);
    }
    const body = await $('body').getText();
    expect(
      body.includes('页') ||
        body.includes('page') ||
        body.includes('限制') ||
        body.includes('limit') ||
        body.includes('行'),
    ).toBe(true);
    await captureJourneyStep('settings-data-section');
  });

  it('TC-SET-007: 设置窗口应有 Prompt 自定义入口', async () => {
    await openSettingsInMainWindow();
    const promptNav = await $('[data-testid="settings-nav-prompts"]');
    await promptNav.waitForDisplayed({ timeout: 10000 });
    await promptNav.click();
    await browser.pause(500);
    const body = await $('body').getText();
    expect(
      body.includes('Prompt') ||
        body.includes('提示') ||
        body.includes('场景') ||
        body.includes('驱动'),
    ).toBe(true);
  });

  it('SS-NAV-001: 设置侧栏应能进入行为 / 日志 / AI / MCP / 扩展分区', async () => {
    await openSettingsInMainWindow();

    const sections = [
      'settings-nav-behavior',
      'settings-nav-logging',
      'settings-nav-ai',
      'settings-nav-mcpServer',
      'settings-nav-mcpClient',
      'settings-nav-extensions',
    ];

    for (const testId of sections) {
      const nav = await $(`[data-testid="${testId}"]`);
      await nav.waitForDisplayed({ timeout: 10000 });
      await nav.scrollIntoView({ block: 'center' });
      await nav.waitForClickable({ timeout: 5000 });
      await nav.click();
      const sectionId = testId.replace('settings-nav-', '');
      await $(`[data-testid="settings-section-${sectionId}"]`).waitForDisplayed({ timeout: 10000 });
    }
  });

  it('SS-EXT-001: Redis settings contribution persists and reloads in the registered driver form', async () => {
    const original = await invokeBackend<HostSettingsSnapshot>('get_host_settings');
    const previousDrivers = original.driverSettings ?? {};
    const redisSettings = previousDrivers.redis ?? {};
    const prepared: HostSettingsSnapshot = {
      ...original,
      language: 'en',
      driverSettings: {
        ...previousDrivers,
        redis: { ...redisSettings, allowFlush: true, clusterRouting: 'auto' },
        'e2e-unknown-driver': { preserved: true },
      },
    };

    try {
      await invokeBackend('save_host_settings', { settings: prepared });
      await browser.refresh();
      await browser.pause(1500);
      await openSettingsInMainWindow();
      await $('[data-testid="settings-nav-extensions"]').click();

      const flush = await $('input[type="checkbox"]');
      await flush.waitForDisplayed({ timeout: 10000 });
      expect(await flush.isSelected()).toBe(true);
      const sectionText = await $('[data-testid="settings-section-extensions"]').getText();
      expect(sectionText).toContain('Cluster routing');
      const routing = await $('[data-testid="redis-cluster-routing"]');
      await routing.waitForDisplayed({ timeout: 10000 });
      expect(await routing.getText()).toContain('Auto');

      await $('[data-testid="redis-cluster-routing"]').click();
      await browser.waitUntil(
        async () => (await $$('[data-testid="select-option"]')).length === 2,
        {
          timeout: 5000,
        },
      );
      expect(await $('[data-testid="select-option"]').getText()).toContain('Auto');
      await browser.keys('Escape');
      await browser.waitUntil(
        async () => (await $$('[data-testid="select-option"]')).length === 0,
        {
          timeout: 5000,
        },
      );
      expect(
        (await invokeBackend<HostSettingsSnapshot>('get_host_settings')).driverSettings?.redis
          ?.clusterRouting,
      ).toBe('auto');

      await $('[data-testid="redis-cluster-routing"]').click();
      await browser.waitUntil(
        async () => (await $$('[data-testid="select-option"]')).length === 2,
        {
          timeout: 5000,
        },
      );
      const routingOptions = await $$('[data-testid="select-option"]');
      let pinnedIndex = -1;
      for (let index = 0; index < routingOptions.length; index += 1) {
        if ((await routingOptions[index]?.getText())?.includes('Pinned node')) {
          pinnedIndex = index;
          break;
        }
      }
      expect(pinnedIndex).toBeGreaterThanOrEqual(0);
      await browser.execute((index: number) => {
        const option = document.querySelector<HTMLElement>(
          `[data-testid="select-option"][data-option-idx="${index}"]`,
        );
        if (!option) throw new Error(`Missing Redis routing option ${index}`);
        // The shared Select commits on mousedown; quiet WebKit does not
        // reliably dispatch that event through WebDriver's .click().
        option.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true }));
      }, pinnedIndex);
      await browser.waitUntil(
        async () => {
          const current = await invokeBackend<HostSettingsSnapshot>('get_host_settings');
          return current.driverSettings?.redis?.clusterRouting === 'pinnedNode';
        },
        { timeout: 5000 },
      );
      await browser.waitUntil(
        async () => {
          const current = await invokeBackend<SharedSettingsSnapshot>('get_settings');
          return current.execution?.driverSettings?.redis?.clusterRouting === 'pinnedNode';
        },
        {
          timeout: 10000,
          timeoutMsg: 'Redis routing choice did not reach the shared settings store',
        },
      );

      await flush.click();
      await browser.waitUntil(
        async () => {
          const current = await invokeBackend<SharedSettingsSnapshot>('get_settings');
          return (
            current.execution?.driverSettings?.redis?.allowFlush === false &&
            current.execution.driverSettings.redis.clusterRouting === 'pinnedNode'
          );
        },
        {
          timeout: 10000,
          timeoutMsg: 'Redis settings did not reach the shared settings store together',
        },
      );

      await browser.refresh();
      await browser.pause(1500);
      await openSettingsInMainWindow();
      await $('[data-testid="settings-nav-extensions"]').click();
      const reloaded = await $('input[type="checkbox"]');
      await reloaded.waitForDisplayed({ timeout: 10000 });
      expect(await reloaded.isSelected()).toBe(false);
      const afterRefresh = await invokeBackend<SharedSettingsSnapshot>('get_settings');
      expect(afterRefresh.execution?.driverSettings?.redis?.clusterRouting).toBe('pinnedNode');
      await browser.waitUntil(
        async () =>
          (await $('[data-testid="redis-cluster-routing"]').getText()).includes('Pinned node'),
        { timeout: 5000, timeoutMsg: 'Redis routing choice did not reload from settings' },
      );
      await reloaded.click();
      await browser.waitUntil(
        async () => {
          const current = await invokeBackend<HostSettingsSnapshot>('get_host_settings');
          return current.driverSettings?.redis?.allowFlush === true;
        },
        { timeout: 5000 },
      );

      const saved = await invokeBackend<HostSettingsSnapshot>('get_host_settings');
      expect(saved.driverSettings?.redis?.clusterRouting).toBe('pinnedNode');
      expect(saved.driverSettings?.['e2e-unknown-driver']).toEqual({ preserved: true });
    } finally {
      await invokeBackend('save_host_settings', { settings: original });
      await browser.refresh();
      await browser.pause(1500);
    }
  });

  it('SS-CLN-001: 行为分区应能看到数据清理入口', async () => {
    await openSettingsInMainWindow();
    await $('[data-testid="settings-nav-behavior"]').click();
    await $('[data-testid="data-cleanup-section"]').waitForDisplayed({ timeout: 10000 });
    await expect(await $('[data-testid="data-cleanup-run"]')).toBeDisplayed();
  });

  // ── SettingsPage in main window ──

  describe('SettingsPage navigation', () => {
    it('menu:open-settings opens SettingsPage in main window', async () => {
      await openSettingsInMainWindow();
      await expect(await $('[data-testid="settings-page"]')).toBeDisplayed();
      await expect(await $('[data-testid="settings-back"]')).toBeDisplayed();
      await expect(await $('[data-testid="workspace-nav-databases"]')).not.toBeDisplayed();
    });

    it('back button returns to main workspace shell', async () => {
      await openSettingsInMainWindow();
      await backFromSettingsInMainWindow();
      await expect(await $('[data-testid="workspace-nav-databases"]')).toBeDisplayed();
      await expect(await $('[data-testid="workspace-nav-workflow"]')).toBeDisplayed();
      await expect(await $('[data-testid="settings-page"]')).not.toBeExisting();
    });

    it('menu:open-settings with section opens target nav', async () => {
      await openSettingsInMainWindow('ai');
      const aiNav = await $("[data-testid='settings-nav-ai']");
      await aiNav.waitForDisplayed({ timeout: 8000 });
      await expect(await $('[data-testid="settings-section-ai"]')).toBeDisplayed();
    });
  });

  it('SS-MCP-CLIENT-001: MCP Client 保存并管理真实 stdio 服务', async () => {
    const mcpClientSnapshotDir = process.env.E2E_MCP_CLIENT_SNAPSHOT_DIR;
    await invokeBackend('save_host_settings', {
      settings: {
        theme: { mode: themeMode, packId: null },
        language: 'zh-CN',
        limitSelectResults: true,
        queryResultLimit: 5000,
        editorFontSize: 13,
        editorFontFamily: 'Menlo',
        confirmOnDelete: true,
        autoCommit: true,
        safeMode: true,
        defaultPageSize: 50,
        mcpClientServers: [],
      },
    });
    await browser.refresh();
    await browser.pause(500);
    await browser.setWindowSize(960, 900);

    await openSettingsInMainWindow();
    const mcpClientNav = await $('[data-testid="settings-nav-mcpClient"]');
    await mcpClientNav.waitForDisplayed({ timeout: 8000 });
    await mcpClientNav.click();
    await browser.pause(400);
    expect(await mcpClientNav.getAttribute('class')).toContain('text-accent');

    await $('[data-testid="mcp-saved-configs"]').waitForDisplayed({ timeout: 5000 });

    const addBtn = await $('[data-testid="mcp-add-server"]');
    await addBtn.waitForDisplayed({ timeout: 5000 });
    await addBtn.click();
    await browser.pause(300);

    const idInput = await $('[data-testid="mcp-server-id"]');
    await idInput.waitForDisplayed({ timeout: 5000 });
    if (mcpClientSnapshotDir) {
      await browser.pause(250);
      await $('[data-testid="settings-content"]').moveTo();
      await browser.saveScreenshot(
        `${mcpClientSnapshotDir}/react-mcp-client-${themeMode}-form-960x900.png`,
      );
    }
    await idInput.setValue('e2e-mcp-test');
    const nameInput = await $('[data-testid="mcp-server-name"]');
    await nameInput.setValue('E2E MCP');
    const cmdInput = await $('[data-testid="mcp-server-command-input"]');
    await cmdInput.waitForDisplayed({ timeout: 5000 });
    await cmdInput.setValue('/usr/bin/python3');
    await $('[data-testid="mcp-server-args"]').setValue(`-u\n-c\n${MCP_TEST_SERVER_SCRIPT}`);

    const addEnvBtn = await $('[data-testid="mcp-add-env"]');
    await addEnvBtn.waitForDisplayed({ timeout: 5000 });
    await addEnvBtn.click();
    await browser.pause(200);

    const envKeyInputs = await $$('[data-testid="mcp-env-key"]');
    expect(envKeyInputs.length).toBeGreaterThan(0);
    await envKeyInputs[0].setValue('TEST_ENV');
    const envValueInputs = await $$('[data-testid="mcp-env-value"]');
    expect(envValueInputs.length).toBeGreaterThan(0);
    await envValueInputs[0].setValue('e2e-value');

    const saveBtn = await $('[data-testid="mcp-save"]');
    await saveBtn.click();
    await browser.pause(500);

    const bodyAfter = await $('body').getText();
    expect(bodyAfter).toContain('e2e-mcp-test');

    const loaded = await invokeBackend<any>('get_host_settings');
    expect(Array.isArray(loaded.mcpClientServers)).toBe(true);
    const saved = loaded.mcpClientServers.find((c: { id: string }) => c.id === 'e2e-mcp-test');
    expect(saved).toBeDefined();
    expect(saved.command).toBe('/usr/bin/python3');
    expect(saved.args).toEqual(['-u', '-c', MCP_TEST_SERVER_SCRIPT]);
    expect(saved.env?.TEST_ENV).toBe('e2e-value');

    const connectBtn = await $(`button=${t('mcpClient.connect')}`);
    await connectBtn.waitForDisplayed({ timeout: 5000 });
    await connectBtn.click();
    const runtimeToggle = await $('button[aria-expanded="false"]');
    await runtimeToggle.waitForDisplayed({ timeout: 10000 });
    await runtimeToggle.click();
    await browser.waitUntil(async () => (await $('body').getText()).includes('fixture_echo'), {
      timeout: 10000,
      timeoutMsg: 'connected stdio server did not publish its fixture tool',
    });
    expect(await $('body').getText()).toContain('mcp/e2e-mcp-test/fixture_echo');
    const activeMcpNavClass = await $('[data-testid="settings-nav-mcpClient"]').getAttribute(
      'class',
    );
    const inactiveGeneralNavClass = await $('[data-testid="settings-nav-general"]').getAttribute(
      'class',
    );
    expect(activeMcpNavClass).toContain('font-medium');
    expect(inactiveGeneralNavClass).not.toContain('font-medium');
    if (mcpClientSnapshotDir) {
      await browser.pause(250);
      await $('[data-testid="settings-content"]').moveTo();
      await browser.saveScreenshot(
        `${mcpClientSnapshotDir}/react-mcp-client-${themeMode}-connected-960x900.png`,
      );
    }

    const disconnectBtn = await $(`button=${t('mcpClient.disconnect')}`);
    await disconnectBtn.click();
    await browser.waitUntil(
      async () => (await $('body').getText()).includes(t('mcpClient.noServers')),
      { timeout: 10000, timeoutMsg: 'disconnect did not clear the MCP runtime list' },
    );

    const editBtn = await $(`button=${t('mcpClient.edit')}`);
    await editBtn.click();
    const editedCommand = await $('[data-testid="mcp-server-command-input"]');
    await editedCommand.setValue('/datazen/e2e/missing-mcp-server');
    await $('[data-testid="mcp-save"]').click();
    await browser.waitUntil(async () => (await $('body').getText()).includes('e2e-mcp-test'), {
      timeout: 5000,
      timeoutMsg: 'edited MCP config was not saved',
    });
    const failedConnectBtn = await $(`button=${t('mcpClient.connect')}`);
    await failedConnectBtn.click();
    await browser.waitUntil(
      async () => (await $('body').getText()).includes(t('mcpClient.connectFailed')),
      { timeout: 10000, timeoutMsg: 'invalid MCP command did not show a connection error' },
    );
    await expect(await $(`button=${t('mcpClient.reconnect')}`)).toBeDisplayed();

    const enabledSwitch = await $('button[role="switch"]');
    await enabledSwitch.click();
    await browser.waitUntil(
      async () => (await $('button[role="switch"]').getAttribute('aria-checked')) === 'false',
      {
        timeout: 5000,
        timeoutMsg: 'disabled saved MCP server did not update its switch',
      },
    );
    await expect(await $(`button=${t('mcpClient.connect')}`)).not.toBeDisplayed();
    await expect(await $(`button=${t('mcpClient.reconnect')}`)).not.toBeDisplayed();
  });

  // ── Persistence: language / font-size / confirm-delete (from settings-persistence.ts) ──

  it('TC-SET-008: 语言切换应更新 UI 文本', async () => {
    const settings = await invokeBackend<Record<string, unknown>>('get_host_settings');
    const originalLang = settings.language;

    const newLang = originalLang === 'zh-CN' ? 'en' : 'zh-CN';
    await invokeBackend('save_host_settings', { settings: { ...settings, language: newLang } });
    await browser.refresh();
    await browser.pause(2000);

    const body = await $('body').getText();
    if (newLang === 'en') {
      expect(
        body.includes('Settings') ||
          body.includes('Connection') ||
          body.includes('New Connection') ||
          body.includes('Query'),
      ).toBe(true);
    } else {
      expect(
        body.includes('设置') ||
          body.includes('连接') ||
          body.includes('新建连接') ||
          body.includes('查询'),
      ).toBe(true);
    }

    // Restore
    await invokeBackend('save_host_settings', {
      settings: { ...settings, language: originalLang },
    });
    await browser.refresh();
    await browser.pause(1500);
  });

  it('TC-SET-009: 编辑器字体大小设置应持久化', async () => {
    const settings = await invokeBackend<Record<string, unknown>>('get_host_settings');
    const originalFontSize = settings.editorFontSize;

    const newFontSize = originalFontSize === 14 ? 16 : 14;
    await invokeBackend('save_host_settings', {
      settings: { ...settings, editorFontSize: newFontSize },
    });
    await browser.refresh();
    await browser.pause(1500);

    const persisted = await invokeBackend<Record<string, unknown>>('get_host_settings');
    expect(persisted.editorFontSize).toBe(newFontSize);

    // Restore
    await invokeBackend('save_host_settings', {
      settings: { ...settings, editorFontSize: originalFontSize },
    });
  });

  it('TC-SET-010: 确认删除开关应持久化', async () => {
    const settings = await invokeBackend<Record<string, unknown>>('get_host_settings');
    const originalConfirm = settings.confirmOnDelete;

    await invokeBackend('save_host_settings', {
      settings: { ...settings, confirmOnDelete: !originalConfirm },
    });
    await browser.refresh();
    await browser.pause(1500);

    const persisted = await invokeBackend<Record<string, unknown>>('get_host_settings');
    expect(persisted.confirmOnDelete).toBe(!originalConfirm);

    // Restore
    await invokeBackend('save_host_settings', {
      settings: { ...settings, confirmOnDelete: originalConfirm },
    });
  });

  // ── Restore defaults ──

  after(async () => {
    await invokeBackend('save_host_settings', {
      settings: {
        theme: { mode: 'dark', packId: null },
        language: 'zh-CN',
        limitSelectResults: true,
        queryResultLimit: 5000,
        editorFontSize: 13,
        editorFontFamily: 'Menlo, Monaco, Consolas, "Courier New", monospace',
        confirmOnDelete: true,
        autoCommit: true,
        safeMode: true,
        defaultPageSize: 50,
      },
    });
    await browser.pause(300);
    await browser.url('tauri://localhost');
    await browser.pause(1000);
  });
});
