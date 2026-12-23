import { expect, browser, $, $$ } from '@wdio/globals';
import { invokeBackend, openSettingsInMainWindow } from '../helpers.js';
import { t } from '../i18n.js';

type HostSettings = Record<string, unknown> & {
  theme: { mode: string; packId: string | null };
};

type PromptInfo = {
  scenario: string;
  source: 'default' | 'driver' | 'user';
  system: string;
};

const SCENARIO = 'nl2sql';
const INPUT =
  'Dark prompt round-trip — 中文.\nPreserve {{db_type}} and {{schema}} verbatim.\nTrailing marker: Ω.';
const CANCELLED_DRAFT = 'Cancel this synthetic prompt draft — 不应保存.';

async function readPrompt(): Promise<PromptInfo> {
  const prompts = await invokeBackend<PromptInfo[]>('prompt_list', { driverType: null });
  const prompt = prompts.find((item) => item.scenario === SCENARIO);
  if (!prompt) throw new Error(`Missing prompt scenario ${SCENARIO}`);
  return prompt;
}

async function readPreview(): Promise<string> {
  return browser.execute(() => document.querySelector('pre')?.textContent ?? '');
}

async function openFirstPromptEditor(): Promise<void> {
  const editButtons = await $$(`button=${t('settings.prompts.edit')}`);
  if (editButtons.length !== 10) {
    throw new Error(`Expected ten prompt scenario cards, found ${editButtons.length}`);
  }
  await editButtons[0].click();
}

describe('Settings → Prompts Dark (React/Tauri headless)', () => {
  let originalSettings: HostSettings | undefined;
  let originalPrompt: PromptInfo | undefined;

  before(async () => {
    originalSettings = await invokeBackend<HostSettings>('get_host_settings');
    originalPrompt = await readPrompt();
    await invokeBackend<void>('save_host_settings', {
      settings: { ...originalSettings, theme: { mode: 'dark', packId: null } },
    });
    await browser.refresh();
    await browser.waitUntil(
      async () => browser.execute(() => document.documentElement.classList.contains('dark')),
      { timeout: 10000, timeoutMsg: 'isolated React/Tauri window did not enter Dark mode' },
    );
    await openSettingsInMainWindow('prompts');
  });

  after(async () => {
    if (originalPrompt) {
      if (originalPrompt.source === 'user') {
        await invokeBackend<void>('prompt_set_override', {
          entry: {
            driverType: '*',
            scenario: SCENARIO,
            system: originalPrompt.system,
          },
        });
      } else {
        await invokeBackend<void>('prompt_remove_override', {
          driverType: '*',
          scenario: SCENARIO,
        });
      }
    }
    if (originalSettings) {
      await invokeBackend<void>('save_host_settings', { settings: originalSettings });
    }
  });

  it('validates Cancel, multiline Unicode input, exact save and restart persistence', async () => {
    expect(await browser.execute(() => document.documentElement.classList.contains('dark'))).toBe(
      true,
    );
    const baseline = await readPrompt();

    await openFirstPromptEditor();
    const cancelledField = await $('textarea');
    await cancelledField.setValue(CANCELLED_DRAFT);
    expect(await cancelledField.getValue()).toBe(CANCELLED_DRAFT);
    await $(`button=${t('common.cancel')}`).click();
    expect(await readPrompt()).toEqual(baseline);

    await openFirstPromptEditor();
    const field = await $('textarea');
    await field.setValue(INPUT);
    expect(await field.getValue()).toBe(INPUT);
    await $(`button=${t('common.save')}`).click();

    await browser.waitUntil(
      async () => {
        const saved = await readPrompt();
        return saved.source === 'user' && saved.system === INPUT;
      },
      { timeout: 10000, timeoutMsg: 'prompt input did not persist exactly after Save' },
    );
    await browser.waitUntil(async () => (await readPreview()) === INPUT, {
      timeout: 5000,
      timeoutMsg: 'saved prompt preview did not preserve newlines and template variables',
    });

    await browser.refresh();
    await openSettingsInMainWindow('prompts');
    expect(await browser.execute(() => document.documentElement.classList.contains('dark'))).toBe(
      true,
    );
    await browser.waitUntil(async () => (await readPreview()) === INPUT, {
      timeout: 10000,
      timeoutMsg: 'saved prompt did not survive a Tauri webview restart',
    });
    expect(await readPrompt()).toMatchObject({ source: 'user', system: INPUT });
  });
});
