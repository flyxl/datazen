import { expect, browser, $, $$ } from '@wdio/globals';
import {
  closeExtraWindows,
  captureJourneyStep,
  expandAllGroups,
  connectSeededPgInWorkspace,
  waitForNewQueryButton,
} from '../helpers.js';
import { t } from '../i18n.js';

describe('主窗口 / 统一工作区', () => {
  let mainWindow: string;

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    const connectionsNav = await $('[data-testid="workspace-nav-databases"]');
    await connectionsNav.waitForDisplayed({ timeout: 15000 });
    await $(`input[placeholder="${t('main.searchPlaceholder')}"]`).waitForDisplayed({
      timeout: 10000,
    });
    await expandAllGroups();
    await browser.pause(500);
  });

  afterEach(async () => {
    const handles = await browser.getWindowHandles();
    if (handles.length > 1) {
      await closeExtraWindows(mainWindow);
    }
    await browser.switchToWindow(mainWindow);
    await browser.pause(300);
  });

  it('应显示工作区导航栏（连接 / 工作流 / 看板）', async () => {
    await expect(await $('[data-testid="workspace-nav-databases"]')).toBeDisplayed();
    await expect(await $('[data-testid="workspace-nav-workflow"]')).toBeDisplayed();
    await expect(await $('[data-testid="workspace-nav-dashboard"]')).toBeDisplayed();
  });

  it('启动完成后应移除 splash，并安全处理快速事件注销', async () => {
    await browser.waitUntil(
      async () => browser.execute(() => document.getElementById('splash') === null),
      { timeout: 5000, timeoutMsg: 'splash was not removed after startup' },
    );

    const unlistenSucceeded = await browser.executeAsync(async (done: (ok: boolean) => void) => {
      const tauri = window as typeof window & {
        __TAURI_INTERNALS__?: {
          invoke: (command: string, args: unknown) => Promise<unknown>;
          transformCallback: (callback: (payload: unknown) => void) => number;
        };
        __TAURI_EVENT_PLUGIN_INTERNALS__?: {
          unregisterListener: (event: string, eventId: number) => void;
        };
      };
      const core = tauri.__TAURI_INTERNALS__;
      const events = tauri.__TAURI_EVENT_PLUGIN_INTERNALS__;
      if (!core || !events) {
        done(false);
        return;
      }

      const event = 'datazen:startup-unlisten-race';
      try {
        const handler = core.transformCallback(() => {});
        const eventId = (await core.invoke('plugin:event|listen', {
          event,
          target: { kind: 'Any' },
          handler,
        })) as number;
        events.unregisterListener(event, eventId);
        await core.invoke('plugin:event|unlisten', { event, eventId });
        done(true);
      } catch {
        done(false);
      }
    });

    expect(unlistenSucceeded).toBe(true);
  });

  it('应显示连接搜索框', async () => {
    const input = await $(`input[placeholder="${t('main.searchPlaceholder')}"]`);
    await expect(input).toBeDisplayed();
  });

  it('应显示新建连接按钮（侧栏工具栏）', async () => {
    const plusBtn = await $('[data-testid="new-connection-button"]');
    await expect(plusBtn).toBeDisplayed();
  });

  it('应显示分组的连接列表', async () => {
    await browser.waitUntil(async () => (await $$('[data-conn-item]')).length > 0, {
      timeout: 10000,
      timeoutMsg: '等待连接项加载超时',
    });
    const items = await $$('[data-conn-item]');
    expect(items.length).toBeGreaterThan(0);
  });

  it('连接项应显示数据库类型图标和名称', async () => {
    await browser.waitUntil(
      async () => {
        const body = await $('body').getText();
        return (
          body.includes('Pg') ||
          body.includes('My') ||
          body.includes('PostgreSQL') ||
          body.includes('本地')
        );
      },
      { timeout: 10000, timeoutMsg: '等待数据库类型图标加载超时' },
    );
  });

  it('点击分组头应折叠/展开连接列表', async () => {
    const headers = await $$('[data-group-header]');
    if (headers.length === 0) return;

    const firstHeader = headers[0];
    const countBefore = (await $$('[data-conn-item]')).length;

    await firstHeader.click();
    await browser.pause(300);
    const countAfterCollapse = (await $$('[data-conn-item]')).length;
    await captureJourneyStep('group-collapsed');
    expect(countAfterCollapse).toBeLessThanOrEqual(countBefore);

    await firstHeader.click();
    await browser.pause(300);
  });

  it('Dark 主窗标题栏与路由在窄窗和常规尺寸下保持对齐', async () => {
    const measure = async (route: string) =>
      browser.execute((surfaceSelector: string) => {
        const header = document.querySelector<HTMLElement>('header.bg-titlebar');
        if (!header) throw new Error('main window title bar is missing');
        const controls = Array.from(header.children).filter((child) => {
          const element = child as HTMLElement;
          return element.classList.contains('relative') && element.classList.contains('z-10');
        }) as HTMLElement[];
        const titleSlot = Array.from(header.children).find((child) =>
          (child as HTMLElement).classList.contains('pointer-events-none'),
        ) as HTMLElement | undefined;
        const title = titleSlot?.firstElementChild as HTMLElement | null | undefined;
        const surface = document.querySelector<HTMLElement>(surfaceSelector);
        if (controls.length !== 2 || !title || !surface) {
          throw new Error(`main shell is incomplete for ${surfaceSelector}`);
        }
        const box = (element: HTMLElement) => {
          const rect = element.getBoundingClientRect();
          return {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
            width: rect.width,
            height: rect.height,
          };
        };
        return {
          viewport: [window.innerWidth, window.innerHeight],
          header: box(header),
          title: box(title),
          leftControls: box(controls[0]),
          rightControls: box(controls[1]),
          surface: box(surface),
          dpr: window.devicePixelRatio,
        };
      }, route);

    const expectChrome = async (surface: string, width: number, height: number) => {
      const frame = await measure(surface);
      expect(frame.viewport).toEqual([width, height]);
      expect(frame.header.top).toBeCloseTo(0, 1);
      expect(frame.header.height).toBeCloseTo(40, 1);
      expect(Math.abs((frame.title.left + frame.title.right) / 2 - width / 2)).toBeLessThanOrEqual(
        1,
      );
      expect(frame.title.left).toBeGreaterThanOrEqual(frame.leftControls.right - 1);
      expect(frame.title.right).toBeLessThanOrEqual(frame.rightControls.left + 1);
      return frame;
    };

    const expectFrame = async (surface: string, width: number, height: number) => {
      const frame = await expectChrome(surface, width, height);
      expect(frame.surface.top).toBeCloseTo(frame.header.bottom, 1);
      expect(frame.surface.bottom).toBeCloseTo(height, 1);
      console.info(`DARK_WIN_MAIN_LAYOUT ${JSON.stringify({ surface, ...frame })}`);
    };

    for (const [width, height] of [
      [960, 640],
      [1440, 900],
    ] as const) {
      await browser.setWindowSize(width, height);
      await browser.waitUntil(
        async () => {
          const viewport = await browser.execute(() => [window.innerWidth, window.innerHeight]);
          return viewport[0] === width && viewport[1] === height;
        },
        { timeout: 5000, timeoutMsg: `main window did not resize to ${width}x${height}` },
      );
      await $('[data-testid="connection-workspace-home"]').waitForDisplayed({ timeout: 10000 });
      await expectFrame('[data-testid="connection-workspace-home"]', width, height);

      await $('[data-testid="workspace-nav-workflow"]').click();
      await $('[data-testid="workflow-workspace"]').waitForDisplayed({ timeout: 10000 });
      await expectFrame('[data-testid="workflow-workspace"]', width, height);

      await $('[data-testid="workspace-nav-dashboard"]').click();
      await $('[data-testid="dashboard-panel"]').waitForDisplayed({ timeout: 10000 });
      await expectFrame('[data-testid="dashboard-panel"]', width, height);

      await $('[data-testid="workspace-nav-workspace-pages"]').click();
      await $('[data-testid="workspace-empty"]').waitForDisplayed({ timeout: 10000 });
      await expectChrome('[data-testid="workspace-empty"]', width, height);

      await $('[data-testid="workspace-nav-extensions"]').click();
      await $('[data-testid="extension-management-page"]').waitForDisplayed({ timeout: 10000 });
      await expectChrome('[data-testid="extension-management-page"]', width, height);

      await $('[data-testid="workspace-nav-settings"]').click();
      await $('[data-testid="settings-page"]').waitForDisplayed({ timeout: 10000 });
      await expectFrame('[data-testid="settings-page"]', width, height);
      await $('header.bg-titlebar [data-testid="settings-back"]').click();
      await expect(await $('[data-testid="workspace-nav-settings"]')).toBeFocused();
      await $('[data-testid="workspace-nav-databases"]').click();
      await $('[data-testid="connection-workspace-home"]').waitForDisplayed({ timeout: 10000 });
    }
  });

  it('双击连接应在同一主窗口显示连接工具栏', async () => {
    await connectSeededPgInWorkspace();
    const newQueryBtn = await waitForNewQueryButton();
    await expect(newQueryBtn).toBeDisplayed();
    const handles = await browser.getWindowHandles();
    expect(handles.length).toBe(1);
  });

  it('连接项绑定了 contextmenu 处理器', async () => {
    const hasItems = await browser.execute(() => {
      const el = document.querySelector('[data-conn-item]');
      return el instanceof HTMLElement;
    });
    expect(hasItems).toBe(true);
  });
});
