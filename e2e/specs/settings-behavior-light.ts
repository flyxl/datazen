import { expect, browser } from '@wdio/globals';
import { backFromSettingsInMainWindow, openSettingsInMainWindow } from '../helpers.js';

type HostSettings = Record<string, unknown> & {
  language: string;
  theme: { mode: string; packId: string | null };
  confirmOnDelete: boolean;
  autoCommit: boolean;
  safeMode: boolean;
  confirmDangerousExecution?: boolean;
};
const themeMode: 'light' | 'dark' = process.env.E2E_THEME_MODE === 'dark' ? 'dark' : 'light';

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

describe(`Settings Behavior ${themeMode} (React/Tauri headless)`, () => {
  let originalSettings: HostSettings | undefined;
  const expectedLabels = [
    '删除确认',
    '自动提交',
    '安全模式',
    '关闭安全模式后执行高危 SQL 时弹框确认',
  ];
  const settingFields = [
    'confirmOnDelete',
    'autoCommit',
    'safeMode',
    'confirmDangerousExecution',
  ] as const;

  before(async () => {
    originalSettings = await invokeBackend<HostSettings>('get_host_settings');
    await invokeBackend('save_host_settings', {
      settings: {
        ...originalSettings,
        language: 'zh-CN',
        theme: { mode: themeMode, packId: null },
        confirmOnDelete: true,
        autoCommit: true,
        safeMode: true,
        confirmDangerousExecution: true,
      },
    });
    await openSettingsInMainWindow('behavior');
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

  it('keeps the shared field order and persists four explicit changes', async () => {
    const selectors = await browser.execute(() => {
      const section = document.querySelector<HTMLElement>(
        '[data-testid="settings-section-behavior"]',
      );
      if (!section) throw new Error('Behavior section did not open');
      return Array.from(section.querySelectorAll<HTMLButtonElement>('button[role="switch"]'))
        .slice(0, 4)
        .map((element) => ({
          label: element.getAttribute('aria-label'),
          checked: element.getAttribute('aria-checked'),
          top: element.getBoundingClientRect().top,
        }));
    });
    expect(selectors.map((item) => item.label)).toEqual(expectedLabels);
    expect(selectors.map((item) => item.checked)).toEqual(['true', 'true', 'true', 'true']);
    expect(selectors.map((item) => item.top)).toEqual(
      [...selectors.map((item) => item.top)].sort((a, b) => a - b),
    );

    const toggle = async (label: string) => {
      const clicked = await browser.execute((expectedLabel: string) => {
        const section = document.querySelector<HTMLElement>(
          '[data-testid="settings-section-behavior"]',
        );
        const control = section
          ? Array.from(section.querySelectorAll<HTMLButtonElement>('button[role="switch"]')).find(
              (element) => element.getAttribute('aria-label') === expectedLabel,
            )
          : undefined;
        if (!control) throw new Error(`Missing Behavior switch: ${expectedLabel}`);
        control.click();
        return true;
      }, label);
      expect(clicked).toBe(true);
    };

    for (const [index, label] of expectedLabels.entries()) {
      await toggle(label);
      const field = settingFields[index];
      await browser.waitUntil(
        async () => {
          const settings = await invokeBackend<HostSettings>('get_host_settings');
          return settings[field] === false;
        },
        {
          timeout: 15000,
          timeoutMsg: `${field} did not persist false: ${JSON.stringify(
            await invokeBackend<HostSettings>('get_host_settings'),
          )}`,
        },
      );
    }

    await openSettingsInMainWindow('behavior');
    const persisted = await browser.execute(() =>
      Array.from(
        document.querySelectorAll<HTMLButtonElement>(
          '[data-testid="settings-section-behavior"] button[role="switch"]',
        ),
      )
        .slice(0, 4)
        .map((element) => element.getAttribute('aria-checked')),
    );
    expect(persisted).toEqual(['false', 'false', 'false', 'false']);

    for (const [index, label] of expectedLabels.entries()) {
      await toggle(label);
      const field = settingFields[index];
      await browser.waitUntil(
        async () => {
          const settings = await invokeBackend<HostSettings>('get_host_settings');
          return settings[field] === true;
        },
        {
          timeout: 15000,
          timeoutMsg: `${field} did not persist true: ${JSON.stringify(
            await invokeBackend<HostSettings>('get_host_settings'),
          )}`,
        },
      );
    }
  });
});
