import { expect, browser, $, $$ } from '@wdio/globals';
import { invokeBackend, openSettingsInMainWindow } from '../helpers.js';
import { t } from '../i18n.js';

type EditorSettings = Record<string, unknown> & {
  editorFontSize?: number;
  editorFontFamily?: string;
  sqlSyntaxTheme?: string;
  editorCompletionQuotePolicy?: string;
  editorCompletionIncludeTablePrefix?: boolean;
  enableFkPrediction?: boolean;
  keymapPreset?: string;
  customKeymap?: Record<string, unknown>;
};

type EditorLayout = {
  viewport: [number, number];
  root: [number, number, number, number];
  controls: Array<{ kind: string; label: string; rect: [number, number, number, number] }>;
  orderedLabels: string[];
};

const EDITOR_FIXTURE: {
  editorFontSize: number;
  editorFontFamily: string;
  sqlSyntaxTheme: string;
  editorCompletionQuotePolicy: string;
  editorCompletionIncludeTablePrefix: boolean;
  enableFkPrediction: boolean;
  keymapPreset: string;
  customKeymap: Record<string, unknown>;
  sqlSnippets: unknown[];
} = {
  editorFontSize: 16,
  editorFontFamily: 'monospace',
  sqlSyntaxTheme: 'default',
  editorCompletionQuotePolicy: 'unquoted',
  editorCompletionIncludeTablePrefix: true,
  enableFkPrediction: false,
  keymapPreset: 'default',
  customKeymap: {},
  sqlSnippets: [],
};

async function readSettings(): Promise<EditorSettings> {
  return invokeBackend<EditorSettings>('get_host_settings');
}

async function saveSettings(settings: EditorSettings): Promise<void> {
  await invokeBackend<void>('save_host_settings', { settings });
}

async function waitForField<K extends keyof typeof EDITOR_FIXTURE>(
  field: K,
  value: (typeof EDITOR_FIXTURE)[K],
): Promise<void> {
  await browser.waitUntil(async () => (await readSettings())[field] === value, {
    timeout: 8000,
    timeoutMsg: `Editor setting ${String(field)} did not persist`,
  });
}

async function waitForCustomBinding(action: string, binding: string): Promise<void> {
  await browser.waitUntil(async () => (await readSettings()).customKeymap?.[action] === binding, {
    timeout: 8000,
    timeoutMsg: `Editor custom ${action} shortcut did not persist`,
  });
}

async function selectTriggers() {
  return $$('[data-testid="settings-content"] button[aria-haspopup="listbox"]');
}

async function openEditorSettings(): Promise<void> {
  await openSettingsInMainWindow('editor');
  const editorNav = await $('[data-testid="settings-nav-editor"]');
  await editorNav.waitForDisplayed({ timeout: 10000 });
  await editorNav.click();
  await $('[data-testid="settings-content"]').waitForDisplayed({ timeout: 10000 });
}

async function chooseOption<K extends keyof typeof EDITOR_FIXTURE>(
  index: number,
  label: string,
  field: K,
  value: (typeof EDITOR_FIXTURE)[K],
): Promise<void> {
  const triggers = await selectTriggers();
  expect(triggers.length).toBe(3);
  await triggers[index]!.scrollIntoView();
  await triggers[index]!.click();
  await $('[data-testid="select-listbox"]').waitForDisplayed({ timeout: 5000 });
  const options = await $$('[data-testid="select-option"]');
  let targetIndex = -1;
  let currentIndex = -1;
  for (let optionIndex = 0; optionIndex < options.length; optionIndex += 1) {
    const option = options[optionIndex]!;
    if ((await option.getText()).trim() === label) targetIndex = optionIndex;
    if ((await option.getAttribute('aria-selected')) === 'true') currentIndex = optionIndex;
  }
  if (targetIndex < 0) throw new Error(`Editor option ${label} should be present`);
  if (currentIndex < 0) throw new Error(`Editor selector has no selected option for ${label}`);
  const steps = (targetIndex - currentIndex + options.length) % options.length;
  for (let step = 0; step < steps; step += 1) await browser.keys('ArrowDown');
  await browser.keys('Enter');
  await browser.waitUntil(async () => (await readSettings())[field] === value, {
    timeout: 5000,
    timeoutMsg: `Editor option ${label} did not persist to ${String(field)}`,
  });
}

async function cancelOption(index: number): Promise<void> {
  const triggers = await selectTriggers();
  expect(triggers.length).toBe(3);
  const trigger = triggers[index]!;
  await trigger.scrollIntoView();
  await trigger.click();
  const list = await $('[data-testid="select-listbox"]');
  await list.waitForDisplayed({ timeout: 5000 });
  await browser.keys('Escape');
  await browser.waitUntil(async () => !(await list.isExisting()), {
    timeout: 5000,
    timeoutMsg: 'Editor option list did not close on Escape',
  });
  expect(await trigger.isFocused()).toBe(true);
}

const themeMode: 'light' | 'dark' = process.env.E2E_THEME_MODE === 'dark' ? 'dark' : 'light';
const themeLabel = themeMode === 'dark' ? 'Dark' : 'Light';

describe(`Settings → Editor ${themeLabel} preferences (React/Tauri headless)`, () => {
  let originalSettings: EditorSettings | undefined;
  let originalWindowSize: { width: number; height: number };

  before(async () => {
    originalSettings = await readSettings();
    originalWindowSize = await browser.getWindowSize();
  });

  beforeEach(async () => {
    expect(originalSettings).toBeDefined();
    await saveSettings({
      ...originalSettings!,
      language: 'zh-CN',
      theme: { mode: themeMode, packId: null },
      ...EDITOR_FIXTURE,
    });
    await browser.refresh();
    await browser.setWindowSize(960, 640);
    await openEditorSettings();
  });

  after(async () => {
    try {
      if (originalSettings) await saveSettings(originalSettings);
      await browser.refresh();
    } finally {
      await browser.setWindowSize(originalWindowSize.width, originalWindowSize.height);
    }
  });

  it(`mounts the full preference stack in order and keeps controls inside both ${themeLabel} viewports`, async () => {
    const labels = [
      t('settings.fontSize'),
      t('settings.fontFamily'),
      t('settings.sqlSyntaxTheme'),
      t('settings.editorCompletionQuotePolicy'),
      t('settings.editorCompletionIncludeTablePrefix'),
      t('settings.enableFkPrediction'),
      t('settings.keymap.preset'),
      t('settings.keymap.customize'),
      t('query.snippets'),
    ];
    const layouts: EditorLayout[] = [];

    for (const [width, height] of [
      [960, 640],
      [1440, 900],
    ]) {
      await browser.setWindowSize(width!, height!);
      await openEditorSettings();
      const layout = await browser.execute((orderedLabels: string[]): EditorLayout => {
        const root = document.querySelector<HTMLElement>('[data-testid="settings-content"]');
        if (!root) throw new Error('Settings content is not mounted');
        const rootRect = root.getBoundingClientRect();
        const controls = Array.from(
          root.querySelectorAll<HTMLElement>(
            '[role="slider"], button[aria-haspopup="listbox"], [role="switch"], input[type="text"]',
          ),
        ).map((element) => {
          const rect = element.getBoundingClientRect();
          return {
            kind: element.getAttribute('role') ?? element.tagName.toLowerCase(),
            label:
              element.getAttribute('aria-label') ??
              element.getAttribute('data-testid') ??
              element.getAttribute('placeholder') ??
              '',
            rect: [rect.left, rect.top, rect.width, rect.height] as [
              number,
              number,
              number,
              number,
            ],
          };
        });
        const ordered = orderedLabels.map((label) => root.innerText.indexOf(label));
        if (ordered.some((index) => index < 0)) {
          throw new Error(
            `Missing Editor labels: ${orderedLabels.filter((_, i) => ordered[i] < 0).join(', ')}`,
          );
        }
        if (ordered.some((index, i) => i > 0 && index <= ordered[i - 1]!)) {
          throw new Error('Editor labels are out of reference order');
        }
        if (controls.some((item) => item.rect[2] <= 0 || item.rect[3] <= 0)) {
          throw new Error('An Editor control has no rendered size');
        }
        if (
          controls.some(
            (item) =>
              item.rect[0] < rootRect.left - 1 || item.rect[0] + item.rect[2] > rootRect.right + 1,
          )
        ) {
          throw new Error('An Editor control escapes the settings content width');
        }
        if (root.querySelectorAll('button[aria-haspopup="listbox"]').length !== 3) {
          throw new Error('Expected syntax, quote-policy, and keymap selectors');
        }
        if (root.querySelectorAll('[role="switch"]').length !== 2) {
          throw new Error('Expected table-prefix and FK-prediction switches');
        }
        return {
          viewport: [window.innerWidth, window.innerHeight],
          root: [rootRect.left, rootRect.top, rootRect.width, rootRect.height],
          controls,
          orderedLabels,
        };
      }, labels);
      layouts.push(layout);
    }

    console.log(`SET.EDITOR ${themeLabel} mounted layout ${JSON.stringify(layouts)}`);
    expect(layouts.map((layout) => layout.viewport)).toEqual([
      [960, 640],
      [1440, 900],
    ]);
  });

  it('cancels menus without writes, saves each preference, and reads them after reload', async () => {
    const initial = await readSettings();
    const keys = Object.keys(EDITOR_FIXTURE) as Array<keyof typeof EDITOR_FIXTURE>;
    const initialEditor = Object.fromEntries(keys.map((key) => [key, initial[key]]));

    await cancelOption(0);
    await cancelOption(1);
    let afterCancel = await readSettings();
    expect(Object.fromEntries(keys.map((key) => [key, afterCancel[key]]))).toEqual(initialEditor);

    await browser.execute(() => {
      const control = document.querySelector<HTMLElement>(
        '[data-testid="settings-content"] [role="slider"]',
      );
      control?.focus();
    });
    await browser.keys('ArrowRight');
    await waitForField('editorFontSize', 17);

    const family = await $(
      '[data-testid="settings-content"] input[type="text"]:not([placeholder])',
    );
    await family.scrollIntoView();
    await family.setValue('Fira Code');
    await waitForField('editorFontFamily', 'Fira Code');

    await chooseOption(0, 'Dracula', 'sqlSyntaxTheme', 'dracula');
    await chooseOption(1, t('settings.quotePolicy.both'), 'editorCompletionQuotePolicy', 'both');
    await chooseOption(2, t('settings.keymap.preset.dbeaver'), 'keymapPreset', 'dbeaver');

    const shortcutInputs = await $$(
      '[data-testid="settings-content"] input[placeholder="e.g. Mod-Enter"]',
    );
    expect(shortcutInputs).toHaveLength(6);
    await shortcutInputs[2]!.scrollIntoView();
    await shortcutInputs[2]!.clearValue();
    await shortcutInputs[2]!.setValue('Mod+J');
    await shortcutInputs[3]!.click();
    await browser.waitUntil(
      async () => {
        const settings = await readSettings();
        return settings.customKeymap?.newQuery === 'Mod-J';
      },
      {
        timeout: 8000,
        timeoutMsg: 'The Editor custom New Query shortcut did not persist after leaving its input',
      },
    );

    const prefix = await $(
      `[data-testid="settings-content"] [role="switch"][aria-label="${t('settings.editorCompletionIncludeTablePrefix')}"]`,
    );
    await prefix.scrollIntoView();
    await prefix.click();
    await waitForField('editorCompletionIncludeTablePrefix', false);

    const fk = await $(
      `[data-testid="settings-content"] [role="switch"][aria-label="${t('settings.enableFkPrediction')}"]`,
    );
    await fk.scrollIntoView();
    await fk.click();
    await waitForField('enableFkPrediction', true);

    await browser.refresh();
    await openEditorSettings();
    const restored = await readSettings();
    expect(restored.editorFontSize).toBe(17);
    expect(restored.editorFontFamily).toBe('Fira Code');
    expect(restored.sqlSyntaxTheme).toBe('dracula');
    expect(restored.editorCompletionQuotePolicy).toBe('both');
    expect(restored.editorCompletionIncludeTablePrefix).toBe(false);
    expect(restored.enableFkPrediction).toBe(true);
    expect(restored.keymapPreset).toBe('dbeaver');
    expect(restored.customKeymap?.newQuery).toBe('Mod-J');
    const restoredTriggers = await selectTriggers();
    expect(restoredTriggers).toHaveLength(3);
    expect(await restoredTriggers[0]!.getText()).toContain('Dracula');
    expect(await restoredTriggers[1]!.getText()).toContain(t('settings.quotePolicy.both'));
    expect(await restoredTriggers[2]!.getText()).toContain(t('settings.keymap.preset.dbeaver'));
    const finalSettings = await readSettings();
    expect(finalSettings.customKeymap).toEqual({ newQuery: 'Mod-J' });
  });

  it('edits all six shortcut rows and reads every custom binding after reload', async () => {
    const bindings = [
      { action: 'execute', value: 'Mod-Shift-R' },
      { action: 'executeAll', value: 'Alt-F9' },
      { action: 'newQuery', value: 'Mod-Shift-F9' },
      { action: 'closeTab', value: 'Alt-w' },
      { action: 'saveQuery', value: 'Alt-s' },
      { action: 'formatSql', value: 'Mod-Shift-F8' },
    ];

    for (const [index, binding] of bindings.entries()) {
      const inputs = await $$(
        '[data-testid="settings-content"] input[placeholder="e.g. Mod-Enter"]',
      );
      expect(inputs).toHaveLength(6);
      const field = inputs[index];
      if (!field) throw new Error(`Missing Editor shortcut input at index ${index}`);
      await field.scrollIntoView();
      await field.click();
      await field.clearValue();
      await field.setValue(binding.value);
      if (index + 1 < inputs.length) {
        await inputs[index + 1]!.click();
      } else {
        await browser.execute(() => {
          if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
        });
      }
      await waitForCustomBinding(binding.action, binding.value);
    }

    const expected = Object.fromEntries(bindings.map(({ action, value }) => [action, value]));
    expect((await readSettings()).customKeymap).toEqual(expected);
    await browser.refresh();
    await openEditorSettings();
    expect((await readSettings()).customKeymap).toEqual(expected);
    expect(
      await $$('[data-testid="settings-content"] input[placeholder="e.g. Mod-Enter"]'),
    ).toHaveLength(6);

    const reset = await $(`button*=${t('settings.keymap.resetCustom')}`);
    await reset.scrollIntoView();
    await reset.click();
    await browser.waitUntil(
      async () => {
        return Object.keys((await readSettings()).customKeymap ?? {}).length === 0;
      },
      {
        timeout: 8000,
        timeoutMsg: 'Editor Reset did not clear the supported custom bindings',
      },
    );
    await browser.refresh();
    await openEditorSettings();
    expect((await readSettings()).customKeymap).toEqual({});
  });
});
