import { expect, browser, $ } from '@wdio/globals';
import { openSettingsInMainWindow } from '../helpers.js';
import { t } from '../i18n.js';

type StoredSnippet = {
  id: string;
  prefix: string;
  descriptionKey: string;
  template: string;
};

type StoredSettings = Record<string, unknown> & {
  sqlSnippets?: StoredSnippet[];
};

type TauriInternals = {
  invoke: (command: string, args: Record<string, unknown>) => Promise<unknown>;
};

const themeMode: 'light' | 'dark' = process.env.E2E_THEME_MODE === 'dark' ? 'dark' : 'light';
const themeLabel = themeMode === 'dark' ? 'Dark' : 'Light';

async function invokeBackend<T>(command: string, args: Record<string, unknown> = {}): Promise<T> {
  const result = await browser.executeAsync(
    (cmd: string, serializedArgs: string, done: (result: unknown) => void) => {
      const internals = (window as Window & { __TAURI_INTERNALS__?: TauriInternals })
        .__TAURI_INTERNALS__;
      if (!internals) {
        done({ __error: 'Tauri IPC is unavailable' });
        return;
      }
      void internals
        .invoke(cmd, JSON.parse(serializedArgs) as Record<string, unknown>)
        .then(done)
        .catch((error: unknown) => done({ __error: String(error) }));
    },
    command,
    JSON.stringify(args),
  );
  if (result && typeof result === 'object' && '__error' in result) {
    throw new Error(String((result as { __error: unknown }).__error));
  }
  return result as T;
}

async function openEditorSettings(): Promise<void> {
  await openSettingsInMainWindow('editor');
  const editorNav = await $('[data-testid="settings-nav-editor"]');
  await editorNav.waitForDisplayed({ timeout: 10000 });
  await editorNav.click();
  await $(`button=${t('query.snippets.add')}`).waitForDisplayed({ timeout: 10000 });
}

describe(`Settings → Editor custom SQL snippets (${themeLabel})`, () => {
  let originalSettings: StoredSettings | undefined;

  before(async () => {
    originalSettings = await invokeBackend<StoredSettings>('get_host_settings');
    const originalTheme =
      typeof originalSettings.theme === 'object' && originalSettings.theme !== null
        ? (originalSettings.theme as Record<string, unknown>)
        : {};
    await invokeBackend<void>('save_host_settings', {
      settings: {
        ...originalSettings,
        theme: { ...originalTheme, mode: themeMode, packId: null },
        sqlSnippets: [],
      },
    });
    await browser.refresh();
    await browser.pause(600);
  });

  after(async () => {
    if (originalSettings) {
      await invokeBackend<void>('save_host_settings', { settings: originalSettings });
      await browser.refresh();
    }
  });

  it('creates, validates, edits, cancels, deletes and reloads a persisted snippet', async () => {
    await openEditorSettings();
    await $(`button=${t('query.snippets.add')}`).click();

    const prefix = await $('#snippet-prefix');
    const description = await $(
      `input[placeholder="${t('query.snippets.descriptionPlaceholder')}"]`,
    );
    const template = await $('#snippet-template');
    const dialog = await $('[role="dialog"]');
    await dialog.waitForDisplayed({ timeout: 5000 });

    await prefix.setValue('42-invalid');
    await template.setValue('SELECT 42;');
    await $(`button=${t('common.save')}`).click();
    await expect(await $('[role="dialog"]')).toBeDisplayed();
    expect(await dialog.getText()).toContain(t('query.snippets.prefixInvalid'));

    const snippetPrefix = `rune_${themeMode}_lifecycle`;
    const firstTemplate = 'SELECT id FROM users WHERE active = 1;';
    await prefix.setValue(snippetPrefix);
    await description.setValue(`${themeLabel} lifecycle snippet`);
    await template.setValue(firstTemplate);
    await $(`button=${t('common.save')}`).click();
    await browser.waitUntil(async () => !(await dialog.isDisplayed().catch(() => false)), {
      timeout: 5000,
      timeoutMsg: 'snippet creation dialog did not close after Save',
    });

    let stored = await invokeBackend<StoredSettings>('get_host_settings');
    let snippet = stored.sqlSnippets?.find((item) => item.prefix === snippetPrefix);
    expect(snippet).toBeDefined();
    expect(snippet?.template).toBe(firstTemplate);
    expect(await $(`=${snippetPrefix}`)).toBeDisplayed();

    await browser.refresh();
    await browser.pause(600);
    await openEditorSettings();
    expect(await $(`=${snippetPrefix}`)).toBeDisplayed();

    await $(`button[title="${t('query.snippets.edit')}"]`).click();
    const editTemplate = await $('#snippet-template');
    const updatedTemplate = 'SELECT id, email FROM users WHERE active = 1;';
    await editTemplate.setValue(updatedTemplate);
    await $(`button=${t('common.save')}`).click();
    await browser.waitUntil(async () => !(await dialog.isDisplayed().catch(() => false)), {
      timeout: 5000,
      timeoutMsg: 'snippet edit dialog did not close after Save',
    });
    stored = await invokeBackend<StoredSettings>('get_host_settings');
    snippet = stored.sqlSnippets?.find((item) => item.prefix === snippetPrefix);
    expect(snippet?.template).toBe(updatedTemplate);

    await $(`button=${t('query.snippets.add')}`).click();
    await $('#snippet-prefix').setValue('rune_cancelled_draft');
    await $('#snippet-template').setValue('SELECT 0;');
    await $(`button=${t('common.cancel')}`).click();
    stored = await invokeBackend<StoredSettings>('get_host_settings');
    expect(stored.sqlSnippets?.some((item) => item.prefix === 'rune_cancelled_draft')).toBe(false);

    await $(`[data-testid="delete-snippet-${snippet?.id}"]`).click();
    const confirmDialog = await $('[role="dialog"]');
    await confirmDialog.waitForDisplayed({ timeout: 5000 });
    expect(await confirmDialog.getText()).toContain(snippetPrefix);
    await $(`[data-testid="confirm-dialog-cancel"]`).click();
    expect(await $(`=${snippetPrefix}`)).toBeDisplayed();
    await $(`[data-testid="delete-snippet-${snippet?.id}"]`).click();
    await $('[data-testid="confirm-dialog-ok"]').click();
    await browser.waitUntil(
      async () =>
        !(await $(`=${snippetPrefix}`)
          .isDisplayed()
          .catch(() => false)),
      {
        timeout: 5000,
        timeoutMsg: 'confirmed snippet deletion did not remove its row',
      },
    );
    stored = await invokeBackend<StoredSettings>('get_host_settings');
    expect(stored.sqlSnippets?.some((item) => item.prefix === snippetPrefix)).toBe(false);
  });
});
