/**
 * Host E2E: external language pack install journey (Settings → General →
 * Language packs).
 *
 * Fixture: `e2e/fixtures/language-packs/ja.zip` (small ja pack — manifest +
 * settings.json + core.json).
 *
 * Journey:
 *   LP-001 install via webdriver path override → the pack appears in the
 *        language selector (the feature's core acceptance)
 *   LP-002 switching to 日本語 renders fixture translations in Settings
 *   LP-003 removing the *active* pack falls back to English (builtin), the
 *        dropdown entry disappears, and the setting persists as 'en'
 */
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { expect, browser, $ } from '@wdio/globals';
import {
  backFromSettingsInMainWindow,
  captureJourneyStep,
  closeExtraWindows,
  injectDialogCanceled,
  injectDialogPath,
  openSettingsInMainWindow,
  resetDialogQueue,
} from '../helpers.js';

const THIS_DIR = path.dirname(fileURLToPath(import.meta.url));
/** Absolute path handed to the webdriver-only install override. */
const FIXTURE_ZIP = path.resolve(THIS_DIR, '..', 'fixtures', 'language-packs', 'ja.zip');

async function invokeBackend<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  const result = await browser.executeAsync(
    (c: string, a: string, done: (r: unknown) => void) => {
      (
        window as unknown as {
          __TAURI_INTERNALS__: { invoke: (c: string, a: unknown) => Promise<unknown> };
        }
      ).__TAURI_INTERNALS__
        .invoke(c, JSON.parse(a))
        .then((r: unknown) => done(r))
        .catch((e: unknown) => done({ __error: String(e) }));
    },
    cmd,
    JSON.stringify(args),
  );
  if (result && typeof result === 'object' && '__error' in (result as Record<string, unknown>)) {
    throw new Error((result as { __error: string }).__error);
  }
  return result as T;
}

/** Pick an option in the language selector by its trigger test id. */
async function pickLanguageOption(optionLabel: string) {
  await browser.execute(() => {
    const btn = document.querySelector(
      '[data-testid="settings-language-select"]',
    ) as HTMLElement | null;
    if (!btn) throw new Error('language select trigger not found');
    btn.click();
  });
  await browser.waitUntil(
    async () =>
      browser.execute(() => Boolean(document.querySelector('[data-testid="select-listbox"]'))),
    { timeout: 5000, timeoutMsg: 'language select listbox did not open' },
  );
  await browser.execute((option: string) => {
    const list = document.querySelector('[data-testid="select-listbox"]');
    if (!list) throw new Error('select listbox not open');
    const item = Array.from(list.children).find((el) => (el.textContent || '').includes(option));
    if (!item) throw new Error(`language option not found: ${option}`);
    item.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true }));
  }, optionLabel);
  await browser.pause(300);
}

/** The visible text of the settings section title (locale probe). */
async function settingsTitleText(): Promise<string> {
  const el = await $('[data-testid="settings-section-general"] h2');
  return el.getText();
}

async function removePackIfInstalled(): Promise<void> {
  try {
    const packs = await invokeBackend<{ code: string }[]>('list_language_packs');
    for (const pack of packs ?? []) {
      if (pack.code === 'ja') {
        await invokeBackend('remove_language_pack', { code: 'ja' });
      }
    }
  } catch {
    // Not installed — nothing to clean up.
  }
}

describe('Settings language packs (LP-001~LP-003)', () => {
  before(async () => {
    const mainWindow = await browser.getWindowHandle();
    await closeExtraWindows(mainWindow);
    await browser.switchToWindow(mainWindow);
    await resetDialogQueue();
    await removePackIfInstalled();
    // Start from a deterministic builtin language.
    const settings = await invokeBackend<Record<string, unknown>>('get_host_settings');
    await invokeBackend('save_host_settings', {
      settings: { ...settings, language: 'zh-CN' },
    });
    await openSettingsInMainWindow('general');
    const expectedDark = process.env.E2E_THEME_MODE !== 'light';
    await browser.waitUntil(
      async () =>
        (await browser.execute(() => document.documentElement.classList.contains('dark'))) ===
        expectedDark,
      {
        timeout: 5000,
        timeoutMsg: `Settings did not apply the requested ${expectedDark ? 'Dark' : 'Light'} theme`,
      },
    );
  });

  after(async () => {
    try {
      await resetDialogQueue();
      await removePackIfInstalled();
      const settings = await invokeBackend<Record<string, unknown>>('get_host_settings');
      await invokeBackend('save_host_settings', { settings: { ...settings, language: 'zh-CN' } });
      await backFromSettingsInMainWindow();
    } catch {
      // best-effort cleanup
    }
  });

  it('LP-000: shows the matching manual updater before the release version', async () => {
    const layout = await browser.execute(() => {
      const section = document.querySelector('[data-testid="settings-section-general"]');
      const rect = (element: Element | null) => {
        if (!element) return null;
        const bounds = element.getBoundingClientRect();
        return [bounds.x, bounds.y, bounds.width, bounds.height].map(
          (value) => Math.round(value * 10) / 10,
        );
      };
      const variant = Array.from(section?.querySelectorAll('p') ?? []).find((element) =>
        element.textContent?.trim().startsWith('当前构建：'),
      );
      const releases = Array.from(section?.querySelectorAll('button') ?? []).find(
        (element) => element.textContent?.trim() === '打开 Releases 页面',
      );
      const version = Array.from(section?.querySelectorAll('p') ?? []).find((element) =>
        element.textContent?.trim().startsWith('DataZen v'),
      );
      const updateTitle = Array.from(section?.querySelectorAll('h2') ?? []).find((element) =>
        element.textContent?.trim().startsWith('更新'),
      );
      return {
        variantText: variant?.textContent?.trim() ?? null,
        releasesText: releases?.textContent?.trim() ?? null,
        versionText: version?.textContent?.trim() ?? null,
        languagePacks: rect(
          section?.querySelector('[data-testid="settings-language-packs-card"]') ?? null,
        ),
        updateTitle: rect(updateTitle ?? null),
        variant: rect(variant ?? null),
        releases: rect(releases ?? null),
        versionBlock: rect(version?.parentElement ?? null),
      };
    });

    expect(layout.variantText).toBe('当前构建：custom');
    expect(layout.releasesText).toBe('打开 Releases 页面');
    expect(layout.versionText).toMatch(/^DataZen v/);
    const themeLabel = process.env.E2E_THEME_MODE === 'light' ? 'Light' : 'Dark';
    console.log(`[SET.general] React ${themeLabel} geometry`, JSON.stringify(layout));
    expect(layout.languagePacks).not.toBeNull();
    expect(Math.abs((layout.languagePacks as number[])[3] - 71.5)).toBeLessThanOrEqual(0.5);
    expect(layout.updateTitle).not.toBeNull();
    expect(layout.variant).not.toBeNull();
    expect(layout.releases).not.toBeNull();
    expect(layout.versionBlock).not.toBeNull();

    const title = layout.updateTitle as number[];
    const variant = layout.variant as number[];
    const releases = layout.releases as number[];
    const version = layout.versionBlock as number[];
    expect(variant[1] - (title[1] + title[3])).toBe(20);
    expect(releases[1] - (variant[1] + variant[3])).toBe(20);
    expect(version[1] - (releases[1] + releases[3])).toBe(20);
  });

  it('LP-001: reviews and explicitly installs a picked pack from Settings', async () => {
    const settingsBefore = await invokeBackend<{ language?: string }>('get_host_settings');
    expect(settingsBefore.language).toBe('zh-CN');
    expect(
      (await invokeBackend<{ code: string }[]>('list_language_packs')).some((p) => p.code === 'ja'),
    ).toBe(false);

    const open = await $('[data-testid="language-pack-install-open"]');
    await open.click();
    const dialog = await $('[role="dialog"]');
    await dialog.waitForDisplayed({ timeout: 5000 });

    // A failed inspect stays in the select step and does not mutate settings or packs.
    await injectDialogPath(
      path.join(THIS_DIR, '..', 'fixtures', 'language-packs', 'missing-r64.zip'),
    );
    await $('[data-testid="language-pack-install-pick"]').click();
    const error = await $('[data-testid="language-pack-install-error"]');
    await error.waitForDisplayed({ timeout: 8000 });
    expect(await $('[data-testid="language-pack-review"]').isExisting()).toBe(false);
    expect(
      (await invokeBackend<{ code: string }[]>('list_language_packs')).some((p) => p.code === 'ja'),
    ).toBe(false);
    expect((await invokeBackend<{ language?: string }>('get_host_settings')).language).toBe(
      'zh-CN',
    );

    // Canceling the native picker leaves the dialog ready to retry.
    await injectDialogCanceled();
    await $('[data-testid="language-pack-install-pick"]').click();
    await browser.waitUntil(
      async () => !(await $('[data-testid="language-pack-install-error"]').isExisting()),
      {
        timeout: 5000,
        timeoutMsg: 'canceled picker did not clear the prior inspect error',
      },
    );
    await browser.waitUntil(
      async () => $('[data-testid="language-pack-install-pick"]').isEnabled(),
      {
        timeout: 5000,
        timeoutMsg: 'canceled language pack picker did not return to the select step',
      },
    );
    expect(await $('[data-testid="language-pack-review"]').isExisting()).toBe(false);
    expect(await dialog.isDisplayed()).toBe(true);

    // Escape closes the app dialog, performs no write, and restores focus to its Settings opener.
    await browser.execute(() => {
      (
        document.querySelector('[data-testid="language-pack-install-pick"]') as HTMLElement | null
      )?.focus();
    });
    expect(
      await browser.execute(
        () => (document.activeElement as HTMLElement | null)?.dataset.testid ?? null,
      ),
    ).toBe('language-pack-install-pick');
    await browser.keys('Escape');
    await browser.waitUntil(
      async () => browser.execute(() => !document.querySelector('[role="dialog"]')),
      {
        timeout: 5000,
        timeoutMsg: 'Escape did not close the language pack dialog',
      },
    );
    expect(
      await browser.execute(
        () => (document.activeElement as HTMLElement | null)?.dataset.testid ?? null,
      ),
    ).toBe('language-pack-install-open');
    expect(
      (await invokeBackend<{ code: string }[]>('list_language_packs')).some((p) => p.code === 'ja'),
    ).toBe(false);

    // Review is validate-only: the package is visible, but no file or setting is written.
    await open.click();
    await injectDialogPath(FIXTURE_ZIP);
    await $('[data-testid="language-pack-install-pick"]').click();
    const review = await $('[data-testid="language-pack-review"]');
    await review.waitForDisplayed({ timeout: 8000 });
    expect(await review.getText()).toContain('日本語');
    expect(await $('[data-testid="language-pack-review-file"]').getText()).toBe('ja.zip');
    expect(
      (await invokeBackend<{ code: string }[]>('list_language_packs')).some((p) => p.code === 'ja'),
    ).toBe(false);
    expect((await invokeBackend<{ language?: string }>('get_host_settings')).language).toBe(
      'zh-CN',
    );

    const reviewGeometry = await browser.execute(() => {
      const dialog = document.querySelector('[role="dialog"]');
      if (!dialog) return null;
      const rect = (node: Element | null) => {
        if (!node) return null;
        const { x, y, width, height } = node.getBoundingClientRect();
        return [x, y, width, height].map((value) => Math.round(value * 10) / 10);
      };
      return {
        viewport: [window.innerWidth, window.innerHeight],
        dialog: rect(dialog),
        header: rect(dialog.children.item(0)),
        body: rect(dialog.children.item(1)),
        footer: rect(dialog.children.item(2)),
      };
    });
    expect(reviewGeometry).not.toBeNull();
    const themeLabel = process.env.E2E_THEME_MODE === 'light' ? 'Light' : 'Dark';
    console.log(
      `[R64] React ${themeLabel} language pack review geometry`,
      JSON.stringify(reviewGeometry),
    );
    if (process.env.DATAZEN_E2E_R64_SCREENSHOT) {
      await browser.saveScreenshot(process.env.DATAZEN_E2E_R64_SCREENSHOT);
    }
    const geometry = reviewGeometry as {
      viewport: number[];
      dialog: number[];
      header: number[];
      body: number[];
      footer: number[];
    };
    expect(geometry.dialog[0]).toBeGreaterThanOrEqual(0);
    expect(geometry.dialog[1]).toBeGreaterThanOrEqual(0);
    expect(geometry.dialog[0] + geometry.dialog[2]).toBeLessThanOrEqual(geometry.viewport[0]);
    expect(geometry.dialog[1] + geometry.dialog[3]).toBeLessThanOrEqual(geometry.viewport[1]);
    expect(geometry.header[1] + geometry.header[3]).toBeLessThanOrEqual(geometry.body[1]);
    expect(geometry.body[1] + geometry.body[3]).toBeLessThanOrEqual(geometry.footer[1]);

    // Back and reopen prove that review alone is not an install confirmation.
    await $('[data-testid="language-pack-install-back"]').click();
    expect(await $('[data-testid="language-pack-review"]').isExisting()).toBe(false);
    expect(
      (await invokeBackend<{ code: string }[]>('list_language_packs')).some((p) => p.code === 'ja'),
    ).toBe(false);
    await injectDialogPath(FIXTURE_ZIP);
    await $('[data-testid="language-pack-install-pick"]').click();
    await (await $('[data-testid="language-pack-review"]')).waitForDisplayed({ timeout: 8000 });
    await $('[data-testid="language-pack-install-confirm"]').click();
    await browser.waitUntil(
      async () => browser.execute(() => !document.querySelector('[role="dialog"]')),
      {
        timeout: 10000,
        timeoutMsg: 'explicit language pack install did not close the dialog',
      },
    );
    const installed =
      await invokeBackend<{ code: string; label: string; messageCount: number }[]>(
        'list_language_packs',
      );
    const summary = installed.find((pack) => pack.code === 'ja');
    expect(summary).toMatchObject({ code: 'ja', label: '日本語', messageCount: 5 });
    expect((await invokeBackend<{ language?: string }>('get_host_settings')).language).toBe(
      'zh-CN',
    );

    await captureJourneyStep('lp-001-installed');

    // Backend install may not trigger a UI store refresh in all E2E contexts;
    // re-open settings to remount the card and fetch the latest pack list.
    await backFromSettingsInMainWindow();
    await openSettingsInMainWindow('general');

    // The card lists the pack …
    const row = await $('[data-testid="language-pack-row-ja"]');
    await row.waitForDisplayed({ timeout: 8000 });
    // … and the language selector offers 日本語. Pick it and wait until the
    // selection is persisted so the next case starts from a deterministic ja UI.
    await pickLanguageOption('日本語');
    await browser.waitUntil(
      async () => {
        const settings = await invokeBackend<{ language?: string }>('get_host_settings');
        return settings.language === 'ja';
      },
      { timeout: 8000, timeoutMsg: 'language did not persist as ja after selection' },
    );
    await browser.waitUntil(async () => (await settingsTitleText()) === '全般', {
      timeout: 10000,
      timeoutMsg: `expected ja title 全般 after selection, got "${await settingsTitleText()}"`,
    });
    await captureJourneyStep('lp-001-selector-offers-ja');
  });

  it('LP-002: switching to 日本語 renders the fixture translations', async () => {
    // LP-001 selected 日本語; ensure the UI is rendered in that language.
    await browser.waitUntil(
      async () => {
        const settings = await invokeBackend<{ language?: string }>('get_host_settings');
        return settings.language === 'ja';
      },
      { timeout: 8000, timeoutMsg: 'expected persisted language to be ja' },
    );
    await browser.waitUntil(async () => (await settingsTitleText()) === '全般', {
      timeout: 10000,
      timeoutMsg: `expected ja title 全般, got "${await settingsTitleText()}"`,
    });
    const inUse = await $('[data-testid="language-pack-active-ja"]');
    await inUse.waitForDisplayed({ timeout: 5000 });
    await captureJourneyStep('lp-002-ja-rendered');
  });

  it('LP-003: removing the active pack falls back to English and de-lists it', async () => {
    // Keep the journey deterministic even if LP-002's locale render timing
    // differed; removal of the active pack must fall back to English.
    const activeSettings = await invokeBackend<{ language?: string }>('get_host_settings');
    if (activeSettings.language !== 'ja') {
      await pickLanguageOption('日本語');
      await browser.waitUntil(
        async () =>
          (await invokeBackend<{ language?: string }>('get_host_settings')).language === 'ja',
        { timeout: 8000, timeoutMsg: 'failed to re-select ja before removal' },
      );
    }

    await captureJourneyStep('lp-003-before-remove');
    const removeBtn = await $('[data-testid="language-pack-remove-ja"]');
    await removeBtn.waitForDisplayed({ timeout: 5000 });
    await removeBtn.click();

    const confirm = await $('[data-testid="language-pack-remove-confirm"]');
    await confirm.waitForDisplayed({ timeout: 5000 });
    await confirm.click();

    // The interface falls back to English …
    await browser.waitUntil(async () => (await settingsTitleText()) === 'General', {
      timeout: 10000,
      timeoutMsg: 'interface did not fall back to English after pack removal',
    });
    await captureJourneyStep('lp-003-english-fallback');

    // … the persisted language is en …
    const settings = await invokeBackend<{ language?: string }>('get_host_settings');
    expect(settings.language).toBe('en');

    // Ensure we're back on the General settings view so the language selector
    // and pack list assertions below operate on the expected DOM.
    await backFromSettingsInMainWindow();
    await openSettingsInMainWindow('general');

    // … the card row is gone …
    const row = await $('[data-testid="language-pack-row-ja"]');
    await browser.waitUntil(async () => !(await row.isExisting()), {
      timeout: 8000,
      timeoutMsg: 'ja pack row still present after removal',
    });

    // … and the selector no longer offers 日本語.
    await browser.execute(() => {
      const btn = document.querySelector(
        '[data-testid="settings-language-select"]',
      ) as HTMLElement | null;
      if (!btn) throw new Error('language select trigger not found');
      btn.click();
    });
    await browser.waitUntil(
      async () =>
        browser.execute(() => Boolean(document.querySelector('[data-testid="select-listbox"]'))),
      { timeout: 5000, timeoutMsg: 'language select listbox did not open' },
    );
    const hasJa = await browser.execute(() => {
      const list = document.querySelector('[data-testid="select-listbox"]');
      return Array.from(list?.children ?? []).some((el) =>
        (el.textContent || '').includes('日本語'),
      );
    });
    expect(hasJa).toBe(false);
    await captureJourneyStep('lp-003-removed');
  });
});
