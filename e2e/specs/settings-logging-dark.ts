import { randomUUID } from 'node:crypto';
import { mkdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { expect, browser, $ } from '@wdio/globals';
import {
  backFromSettingsInMainWindow,
  invokeBackend,
  openSettingsInMainWindow,
} from '../helpers.js';

interface HostSettingsSnapshot {
  [key: string]: unknown;
}

interface ThemeSettings {
  mode?: string;
  packId?: string | null;
}

const fixtureRoot = path.join(tmpdir(), `datazen-logging-dark-${randomUUID()}`);
const logDirectory = path.join(fixtureRoot, 'logs');
mkdirSync(logDirectory, { recursive: true });

describe('Settings Logging Dark (headless)', () => {
  let originalSettings: HostSettingsSnapshot | undefined;
  let originalSize: { width: number; height: number } | undefined;

  before(async () => {
    originalSettings = await invokeBackend<HostSettingsSnapshot>('get_host_settings');
    const priorTheme = originalSettings.theme;
    const theme: ThemeSettings =
      typeof priorTheme === 'object' && priorTheme !== null ? (priorTheme as ThemeSettings) : {};
    await invokeBackend('save_host_settings', {
      settings: {
        ...originalSettings,
        language: 'zh-CN',
        theme: { ...theme, mode: 'dark', packId: null },
        logLevel: 'warn',
        logPath: logDirectory,
      },
    });
    await openSettingsInMainWindow('logging');
  });

  after(async () => {
    try {
      if (originalSettings) {
        await invokeBackend('save_host_settings', { settings: originalSettings });
      }
    } finally {
      if (originalSize) {
        await browser.setWindowSize(originalSize.width, originalSize.height);
      }
      rmSync(fixtureRoot, { recursive: true, force: true });
      await backFromSettingsInMainWindow();
    }
  });

  it('keeps the Dark logging controls ordered, cancellable, and persistent after reload', async () => {
    originalSize = await browser.getWindowSize();
    const section = await $('[data-testid="settings-section-logging"]');
    await section.waitForDisplayed({ timeout: 10000 });
    const restartHint = await section.$('h2 button[aria-label="日志"]');
    await restartHint.click();
    const restartNote = await $('[role="tooltip"]');
    await restartNote.waitForDisplayed({ timeout: 3000 });
    expect(await restartNote.getText()).toBe('日志配置变更需要重启应用生效');
    await browser.keys('Escape');
    await browser.waitUntil(async () => !(await restartNote.isDisplayed().catch(() => false)), {
      timeout: 3000,
      timeoutMsg: 'Escape did not close the restart hint',
    });

    const initial = await invokeBackend<HostSettingsSnapshot>('get_host_settings');
    expect(initial.logLevel).toBe('warn');
    expect(initial.logPath).toBe(logDirectory);

    const rowTops = await browser.execute(() => {
      const root = document.querySelector<HTMLElement>('[data-testid="settings-section-logging"]');
      if (!root) throw new Error('Logging section did not open');
      const labels = ['日志级别', '日志路径'];
      return labels.map((label) => {
        const node = Array.from(root.querySelectorAll<HTMLElement>('span')).find(
          (candidate) => candidate.textContent?.trim() === label,
        );
        if (!node) throw new Error(`Missing Logging label: ${label}`);
        return node.getBoundingClientRect().top;
      });
    });
    expect(rowTops[0]).toBeLessThan(rowTops[1]!);

    const level = await section.$('button[aria-haspopup="listbox"]');
    expect(await level.getText()).toContain('Warn');
    const viewLogs = await section.$('button*=查看日志');
    const browse = await section.$('button[aria-label="浏览"]');
    const pathInput = await section.$('input');
    expect(await viewLogs.isDisplayed()).toBe(true);
    expect(await browse.isDisplayed()).toBe(true);
    expect(await pathInput.getValue()).toBe(logDirectory);

    const initialSize = await browser.getWindowSize();
    originalSize = initialSize;
    const evidenceDirectory = process.env.DATAZEN_EVIDENCE_DIR;
    for (const size of [
      { width: 960, height: 640 },
      { width: 1440, height: 900 },
    ]) {
      await browser.setWindowSize(size.width, size.height);
      await browser.pause(200);
      await browser.execute(() => {
        const trigger = document.querySelector<HTMLButtonElement>(
          '[data-testid="settings-section-logging"] button[aria-haspopup="listbox"]',
        );
        if (!trigger) throw new Error('Logging level trigger did not mount');
        trigger.focus();
      });
      await browser.keys('Enter');
      const list = await $('[data-testid="select-listbox"]');
      await list.waitForDisplayed({ timeout: 3000 });
      const geometry = await browser.execute(() => {
        const root = document.querySelector<HTMLElement>(
          '[data-testid="settings-section-logging"]',
        );
        const trigger = root?.querySelector<HTMLElement>('button[aria-haspopup="listbox"]');
        const menu = document.querySelector<HTMLElement>('[data-testid="select-listbox"]');
        if (!trigger || !menu) throw new Error('Logging level menu did not mount');
        const rect = (element: HTMLElement) => {
          const bounds = element.getBoundingClientRect();
          return { x: bounds.x, y: bounds.y, width: bounds.width, height: bounds.height };
        };
        return {
          trigger: rect(trigger),
          menu: rect(menu),
          viewport: { width: innerWidth, height: innerHeight },
        };
      });
      expect(geometry.menu.x).toBeCloseTo(geometry.trigger.x, 0);
      expect(geometry.menu.y).toBeGreaterThan(geometry.trigger.y + geometry.trigger.height);
      expect(geometry.menu.x + geometry.menu.width).toBeLessThanOrEqual(geometry.viewport.width);
      expect(geometry.menu.y + geometry.menu.height).toBeLessThanOrEqual(geometry.viewport.height);
      if (evidenceDirectory) {
        await browser.saveScreenshot(
          path.join(evidenceDirectory, `react-logging-dark-${size.width}x${size.height}.png`),
        );
      }
      await browser.keys('Escape');
      await browser.waitUntil(async () => (await list.isDisplayed().catch(() => false)) === false, {
        timeout: 3000,
        timeoutMsg: 'Escape did not close the logging level menu',
      });
      expect(await level.getAttribute('aria-expanded')).toBe('false');
      const focusReturned = await browser.execute(() => {
        const root = document.querySelector<HTMLElement>(
          '[data-testid="settings-section-logging"]',
        );
        return document.activeElement === root?.querySelector('button[aria-haspopup="listbox"]');
      });
      expect(focusReturned).toBe(true);
      expect((await invokeBackend<HostSettingsSnapshot>('get_host_settings')).logLevel).toBe(
        'warn',
      );
    }
    await browser.setWindowSize(initialSize.width, initialSize.height);

    await browser.execute(() => {
      const trigger = document.querySelector<HTMLButtonElement>(
        '[data-testid="settings-section-logging"] button[aria-haspopup="listbox"]',
      );
      if (!trigger) throw new Error('Logging level trigger did not mount');
      trigger.focus();
    });
    await browser.keys('Enter');
    await $('[data-testid="select-listbox"]').waitForDisplayed({ timeout: 3000 });
    const debugIndex = await browser.execute(() =>
      Array.from(document.querySelectorAll<HTMLElement>('[data-testid="select-option"]')).findIndex(
        (candidate) => candidate.textContent?.trim() === 'Debug',
      ),
    );
    expect(debugIndex).toBeGreaterThanOrEqual(0);
    await browser.execute((index: number) => {
      const option = document.querySelector<HTMLElement>(
        `[data-testid="select-option"][data-option-idx="${index}"]`,
      );
      if (!option) throw new Error(`Missing Debug logging option at index ${index}`);
      // Select commits on mousedown; quiet macOS WebKit does not reliably
      // dispatch that event through WebDriver's .click().
      option.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true }));
    }, debugIndex);
    await browser.waitUntil(
      async () =>
        (await invokeBackend<HostSettingsSnapshot>('get_host_settings')).logLevel === 'debug',
      { timeout: 10000, timeoutMsg: 'Debug log level did not persist' },
    );

    await browser.refresh();
    await openSettingsInMainWindow('logging');
    const reopened = await $('[data-testid="settings-section-logging"]');
    await reopened.waitForDisplayed({ timeout: 10000 });
    expect(await reopened.$('button[aria-haspopup="listbox"]').getText()).toContain('Debug');
    expect(await reopened.$('input').getValue()).toBe(logDirectory);
    expect(await reopened.$('button*=查看日志').isDisplayed()).toBe(true);
    expect((await invokeBackend<HostSettingsSnapshot>('get_host_settings')).logLevel).toBe('debug');
  });
});
