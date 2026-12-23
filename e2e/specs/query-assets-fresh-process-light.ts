import { expect, browser, $ } from '@wdio/globals';
import fs from 'node:fs';
import path from 'node:path';
import {
  openQueryTab,
  openSeededPgConnectionWindow,
  releaseHeldSeededSession,
  closeExtraWindows,
  openSettingsInMainWindow,
} from '../helpers.js';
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

const phase = process.env.E2E_QUERY_ASSET_PHASE;
const snippetPrefix = 'rune_fresh_process_asset';
const snippetTemplate = 'SELECT id FROM process_restart_probe;';
const favoriteTitle = 'rune_fresh_process_favorite';
const favoriteFileName = '01ARZ3NDEKTSV4RRFFQ69G5FAV.sql';
const favoriteSql = 'SELECT 314 AS fresh_process_favorite;';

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

function isolatedFavoritesRoot(root: string): string {
  const resolved = path.resolve(root);
  const appDataDir = path.dirname(resolved);
  const appDataName = path.basename(appDataDir);
  if (
    path.dirname(appDataDir) !== path.resolve(process.cwd(), 'e2e') ||
    !(appDataName === '.app-data' || /^\.app-data-port\d+$/.test(appDataName))
  ) {
    throw new Error('refusing to modify favorites outside the isolated E2E profile');
  }
  return resolved;
}

async function editSettingsSection(): Promise<void> {
  await openSettingsInMainWindow('editor');
  const editorNavigation = await $('[data-testid="settings-nav-editor"]');
  await editorNavigation.waitForDisplayed({ timeout: 10000 });
  await editorNavigation.click();
  await $(`button=${t('query.snippets.add')}`).waitForDisplayed({ timeout: 10000 });
}

describe('Query assets after a fresh app process (Light)', () => {
  const mainWindow: { handle?: string } = {};
  let favoritesRoot: string | undefined;

  before(async () => {
    if (phase !== 'write' && phase !== 'verify') {
      throw new Error('E2E_QUERY_ASSET_PHASE must be write or verify');
    }
    mainWindow.handle = await browser.getWindowHandle();
    favoritesRoot = isolatedFavoritesRoot(await invokeBackend<string>('get_favorites_root'));
  });

  after(async () => {
    if (phase !== 'verify') return;
    if (favoritesRoot) fs.rmSync(path.join(favoritesRoot, favoriteFileName), { force: true });
    const settings = await invokeBackend<StoredSettings>('get_host_settings');
    await invokeBackend<void>('save_host_settings', {
      settings: {
        ...settings,
        sqlSnippets: (settings.sqlSnippets ?? []).filter((item) => item.prefix !== snippetPrefix),
      },
    });
    if (mainWindow.handle) await closeExtraWindows(mainWindow.handle);
  });

  it(
    phase === 'write'
      ? 'writes isolated snippet and favorite assets before process exit'
      : 'reads both assets in the restarted app process',
    async () => {
      if (phase === 'write') {
        await editSettingsSection();
        await $(`button=${t('query.snippets.add')}`).click();
        await $('#snippet-prefix').setValue(snippetPrefix);
        await $(`input[placeholder="${t('query.snippets.descriptionPlaceholder')}"]`).setValue(
          'Fresh process persisted snippet',
        );
        await $('#snippet-template').setValue(snippetTemplate);
        await $(`button=${t('common.save')}`).click();
        await browser.waitUntil(
          async () =>
            !(await $('[role="dialog"]')
              .isDisplayed()
              .catch(() => false)),
          {
            timeout: 5000,
            timeoutMsg: 'snippet did not save before the first app process exited',
          },
        );

        const settings = await invokeBackend<StoredSettings>('get_host_settings');
        expect(settings.sqlSnippets?.some((item) => item.prefix === snippetPrefix)).toBe(true);
        if (!favoritesRoot) throw new Error('isolated favorites root was not resolved');
        fs.mkdirSync(favoritesRoot, { recursive: true });
        const favoriteFile = path.join(favoritesRoot, favoriteFileName);
        if (fs.existsSync(favoriteFile))
          throw new Error('fresh-process favorite fixture already exists');
        fs.writeFileSync(
          favoriteFile,
          [
            `-- title: ${favoriteTitle}`,
            '-- connectionId: conn_e2e_pg',
            '-- createdAt: 2026-12-20T00:00:00Z',
            '-- updatedAt: 2026-12-20T00:00:00Z',
            favoriteSql,
            '',
          ].join('\n'),
          'utf8',
        );
        expect(fs.readFileSync(favoriteFile, 'utf8')).toContain(favoriteSql);
        return;
      }

      const settings = await invokeBackend<StoredSettings>('get_host_settings');
      const persistedSnippet = settings.sqlSnippets?.find((item) => item.prefix === snippetPrefix);
      expect(persistedSnippet?.template).toBe(snippetTemplate);
      await editSettingsSection();
      expect(await $(`=${snippetPrefix}`)).toBeDisplayed();

      const originalWindow = mainWindow.handle;
      if (!originalWindow) throw new Error('main app window handle is missing');
      try {
        await releaseHeldSeededSession();
      } catch {
        // The fresh app process may not have opened a bootstrap session.
      }
      // The persisted toolbar can still point at the previous runner's dropped worker DB.
      await browser.execute(() => location.reload());
      await browser.pause(800);
      await openSeededPgConnectionWindow(originalWindow);
      await openQueryTab();
      await $('[data-testid="editor-favorites-toggle"]').click();
      const favoritesPanel = await $('[data-testid="query-favorites-panel"]');
      await favoritesPanel.waitForDisplayed({ timeout: 5000 });
      await browser.waitUntil(
        async () => (await favoritesPanel.getText()).includes(favoriteTitle),
        {
          timeout: 5000,
          timeoutMsg: 'fresh app process did not load the persisted SQL favorite',
        },
      );
      expect(await favoritesPanel.getText()).toContain(favoriteSql);
    },
  );
});
