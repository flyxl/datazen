import { expect, browser, $ } from '@wdio/globals';
import { backFromSettingsInMainWindow, openSettingsInMainWindow } from '../helpers.js';

type HostSettings = Record<string, unknown> & {
  theme: { mode: string; packId: string | null };
};
const themeMode: 'light' | 'dark' = process.env.E2E_THEME_MODE === 'dark' ? 'dark' : 'light';
const themeLabel = themeMode === 'dark' ? '深色' : '浅色';

async function invokeBackend<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  const result = await browser.executeAsync(
    (command: string, argsJson: string, done: (value: unknown) => void) => {
      const internals = (
        window as unknown as {
          __TAURI_INTERNALS__: { invoke: (name: string, payload: unknown) => Promise<unknown> };
        }
      ).__TAURI_INTERNALS__;
      void internals
        .invoke(command, JSON.parse(argsJson) as unknown)
        .then((value: unknown) => done(value))
        .catch((error: unknown) => done({ __error: String(error) }));
    },
    cmd,
    JSON.stringify(args),
  );
  if (result && typeof result === 'object' && '__error' in result) {
    throw new Error(String((result as { __error: unknown }).__error));
  }
  return result as T;
}

describe(`Settings Appearance ${themeMode} (macOS headless)`, () => {
  let originalSettings: HostSettings | undefined;

  before(async () => {
    originalSettings = await invokeBackend<HostSettings>('get_host_settings');
    await invokeBackend('save_host_settings', {
      settings: { ...originalSettings, theme: { mode: themeMode, packId: null } },
    });
    await openSettingsInMainWindow('appearance');
  });

  after(async () => {
    try {
      if (originalSettings) {
        await invokeBackend('save_host_settings', { settings: originalSettings });
      }
    } finally {
      await backFromSettingsInMainWindow();
    }
  });

  it(`keeps the ${themeMode} setting while menu options stay anchored, keyboard navigable, and cancellable`, async () => {
    const originalSize = await browser.getWindowSize();
    const snapshotDir = process.env.E2E_APPEARANCE_SNAPSHOT_DIR;
    try {
      for (const [width, height] of [
        [1440, 900],
        [960, 640],
      ]) {
        await browser.setWindowSize(width, height);
        const scheme = await $('[data-testid="appearance-color-scheme-select"]');
        expect(await scheme.getText()).toContain(themeLabel);
        if (snapshotDir) {
          await browser.saveScreenshot(
            `${snapshotDir}/react-appearance-${themeMode}-${width}x${height}.png`,
          );
        }
        const triggerBox = await browser.execute((selector: string) => {
          const element = document.querySelector<HTMLElement>(selector);
          if (!element) throw new Error(`Missing ${selector}`);
          const rect = element.getBoundingClientRect();
          return { left: rect.left, top: rect.top, width: rect.width, bottom: rect.bottom };
        }, '[data-testid="appearance-color-scheme-select"]');

        await scheme.click();
        const list = await $('[data-testid="select-listbox"]');
        await list.waitForDisplayed({ timeout: 5000 });
        const labels = await browser.execute(() =>
          Array.from(document.querySelectorAll('[data-testid="select-option"]')).map(
            (option) => option.querySelector('span')?.textContent?.trim() ?? '',
          ),
        );
        expect(labels).toEqual(['浅色', '深色', '跟随系统']);

        const listBox = await browser.execute(() => {
          const element = document.querySelector<HTMLElement>('[data-testid="select-listbox"]');
          if (!element) throw new Error('Appearance mode listbox did not open');
          const rect = element.getBoundingClientRect();
          return { left: rect.left, top: rect.top };
        });
        expect(Math.abs(listBox.left - triggerBox.left)).toBeLessThanOrEqual(0.5);
        expect(Math.abs(listBox.top - triggerBox.bottom - 4)).toBeLessThanOrEqual(0.5);

        await browser.keys('ArrowDown');
        const activeAfterFirstMove = await browser.execute(() => {
          const id = document.activeElement?.getAttribute('aria-activedescendant');
          return id
            ? (document.getElementById(id)?.querySelector('span')?.textContent?.trim() ?? null)
            : null;
        });
        if (themeMode === 'light') {
          expect(activeAfterFirstMove).toBe('深色');
          await browser.keys('ArrowDown');
        } else {
          expect(activeAfterFirstMove).toBe('跟随系统');
          await browser.keys('ArrowUp');
        }
        const activeAfterSecondMove = await browser.execute(() => {
          const id = document.activeElement?.getAttribute('aria-activedescendant');
          return id
            ? (document.getElementById(id)?.querySelector('span')?.textContent?.trim() ?? null)
            : null;
        });
        expect(activeAfterSecondMove).toBe(themeMode === 'light' ? '跟随系统' : '深色');

        await browser.keys('Escape');
        expect(await $('[data-testid="select-listbox"]').isExisting()).toBe(false);
        expect(
          await browser.execute(() => document.activeElement?.getAttribute('data-testid') ?? null),
        ).toBe('appearance-color-scheme-select');
      }

      const themePack = await $('[data-testid="appearance-theme-select"]');
      await expect(themePack).toBeDisplayed();
      expect(await themePack.getText()).toContain('内置默认');
      const settings = await invokeBackend<HostSettings>('get_host_settings');
      expect(settings.theme).toEqual({ mode: themeMode, packId: null });
      expect(await $('[data-testid="appearance-error"]').isExisting()).toBe(false);
    } finally {
      await browser.setWindowSize(originalSize.width, originalSize.height);
    }
  });

  it(`persists System and ${themeMode} across a Tauri webview reload`, async () => {
    const chooseMode = async (mode: 'light' | 'dark' | 'system', label: string) => {
      const trigger = await $('[data-testid="appearance-color-scheme-select"]');
      await trigger.click();
      expect(await $$('[data-testid="select-option"]')).toHaveLength(3);
      const keys =
        mode === 'system'
          ? themeMode === 'light'
            ? ['ArrowDown', 'ArrowDown']
            : ['ArrowDown']
          : mode === 'light'
            ? ['ArrowUp', 'ArrowUp']
            : ['ArrowUp'];
      for (const key of keys) await browser.keys(key);
      await browser.keys('Enter');
      await browser.waitUntil(
        async () =>
          (await $('[data-testid="appearance-color-scheme-select"]').getText()).includes(label),
        { timeout: 5000, timeoutMsg: `Appearance did not render ${label}` },
      );
      await browser.waitUntil(
        async () => {
          const settings = await invokeBackend<HostSettings>('get_host_settings');
          return settings.theme.mode === mode;
        },
        { timeout: 10000, timeoutMsg: `Settings did not persist ${mode}` },
      );

      // System must follow the WebView's current OS appearance signal; this
      // reads the isolated app only and does not change the desktop setting.
      if (mode === 'system') {
        const followsWebViewSystem = await browser.execute(
          () =>
            document.documentElement.classList.contains('dark') ===
            window.matchMedia('(prefers-color-scheme: dark)').matches,
        );
        expect(followsWebViewSystem).toBe(true);
      }

      await openSettingsInMainWindow('appearance');
      const reloadedSettings = await invokeBackend<HostSettings>('get_host_settings');
      expect(reloadedSettings.theme.mode).toBe(mode);
      expect(reloadedSettings.theme.packId).toBeNull();
      expect(await $('[data-testid="appearance-color-scheme-select"]').getText()).toContain(label);
    };

    await chooseMode('system', '跟随系统');
    await chooseMode(themeMode, themeLabel === '深色' ? '深色' : '浅色');
  });
});
