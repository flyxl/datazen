import { $, browser, expect } from '@wdio/globals';
import { invokeBackend, openSettingsInMainWindow } from '../helpers.js';

const E2E_THEME_MODE: 'light' | 'dark' = process.env.E2E_THEME_MODE === 'dark' ? 'dark' : 'light';

interface E2eUpdaterState {
  calls: string[];
  scenario: 'available' | 'resolver-error';
  errors: string[];
}

async function updaterCalls(): Promise<string[]> {
  return browser.execute(() => {
    const state = (
      window as unknown as {
        __DATAZEN_E2E_UPDATER_FIXTURE__?: E2eUpdaterState;
      }
    ).__DATAZEN_E2E_UPDATER_FIXTURE__;
    return state?.calls ?? [];
  });
}

async function updaterCallCount(command: string): Promise<number> {
  return (await updaterCalls()).filter((call) => call === command).length;
}

async function waitForUpdaterCall(command: string, count: number): Promise<void> {
  await browser.waitUntil(async () => (await updaterCallCount(command)) >= count, {
    timeout: 10000,
    timeoutMsg: `R73 fixture did not receive ${command} × ${count}`,
  });
}

async function setResolverScenario(scenario: E2eUpdaterState['scenario']): Promise<void> {
  await browser.execute((next: E2eUpdaterState['scenario']) => {
    const state = (
      window as unknown as {
        __DATAZEN_E2E_UPDATER_FIXTURE__?: E2eUpdaterState;
      }
    ).__DATAZEN_E2E_UPDATER_FIXTURE__;
    if (!state) throw new Error('R73 updater fixture was not installed');
    state.scenario = next;
  }, scenario);
}

async function ensureRealMainWindow(): Promise<void> {
  const labels = await invokeBackend<string[]>('plugin:window|get_all_windows');
  if (labels.length === 1 && labels[0] === 'onboarding') {
    const wizard = await browser.getWindowHandle();
    await browser.execute(() => {
      const tauri = (
        window as unknown as {
          __TAURI_INTERNALS__: { invoke(command: string): Promise<unknown> };
        }
      ).__TAURI_INTERNALS__;
      void tauri.invoke('onboarding_complete');
    });
    await browser.waitUntil(
      async () => {
        const main = (await browser.getWindowHandles()).find((handle) => handle !== wizard);
        if (!main) return false;
        await browser.switchToWindow(main);
        return (await invokeBackend<string[]>('plugin:window|get_all_windows')).includes('main');
      },
      { timeout: 20000, timeoutMsg: 'The completed wizard did not create the R73 main window' },
    );
  }
  try {
    await $('[data-testid="workspace-nav-databases"]').waitForDisplayed({ timeout: 20000 });
  } catch (error) {
    const state = await browser.execute(() => {
      const e2e = (
        window as unknown as {
          __DATAZEN_E2E_UPDATER_FIXTURE__?: E2eUpdaterState;
        }
      ).__DATAZEN_E2E_UPDATER_FIXTURE__;
      return {
        url: location.href,
        title: document.title,
        fixtureInstalled: e2e !== undefined,
        readyState: document.readyState,
        scriptSources: Array.from(document.scripts).map((script) => script.src || '[inline]'),
        visibleTestIds: Array.from(document.querySelectorAll<HTMLElement>('[data-testid]'))
          .slice(0, 30)
          .map((node) => node.dataset.testid ?? ''),
        rootText: document.querySelector('#root')?.textContent?.slice(0, 300) ?? null,
        bodyHtml: document.body.innerHTML.slice(0, 500),
        updaterCalls: e2e?.calls ?? [],
        startupErrors: e2e?.errors ?? [],
      };
    });
    throw new Error(`R73 main window did not mount: ${JSON.stringify(state)}; ${String(error)}`);
  }
}

describe('R73 update restart decision from production parent routes', () => {
  it('uses the isolated resolver from the workspace rail and Settings without real install/restart', async () => {
    await ensureRealMainWindow();
    const settings = await invokeBackend<Record<string, unknown>>('get_host_settings');
    const theme = settings.theme;
    const persistedTheme =
      theme && typeof theme === 'object' ? (theme as { mode?: unknown }).mode : undefined;
    expect(persistedTheme).toBe(E2E_THEME_MODE);
    await browser.setWindowSize(960, 640);
    await browser.waitUntil(async () => (await updaterCalls()).length > 0, {
      timeout: 10000,
      timeoutMsg: 'R73 updater fixture did not record the startup resolver call',
    });
    const startupCalls = await updaterCalls();
    expect(startupCalls).toContain('plugin:updater|check');
    const updateButton = await $('[data-testid="workspace-nav-update"]');
    await updateButton.waitForDisplayed({ timeout: 20000 });
    await waitForUpdaterCall('plugin:updater|check', 1);
    expect(await updaterCalls()).not.toContain('plugin:updater|download_and_install');

    // Workspace rail: install resolves through the real updater port and then
    // asks for restart. Escape defers without invoking Tauri's process plugin.
    const railInstallCount = (await updaterCallCount('plugin:updater|download_and_install')) + 1;
    await updateButton.click();
    await waitForUpdaterCall('plugin:updater|download_and_install', railInstallCount);
    const dialog = await $('[role="dialog"]');
    await dialog.waitForDisplayed({ timeout: 10000 });
    await browser.keys('Escape');
    await dialog.waitForExist({ reverse: true, timeout: 10000 });
    await expect(await $('[data-testid="workspace-nav-update"]')).toBeFocused();
    expect(await updaterCalls()).not.toContain('plugin:process|restart');

    // Reload resets only the in-memory store. The fixture stays isolated to
    // this E2E build and reports the same Basic manifest from the real parent.
    await browser.refresh();
    await (await $('[data-testid="workspace-nav-update"]')).waitForDisplayed({ timeout: 20000 });
    await openSettingsInMainWindow('general');

    const check = await $('[data-testid="settings-update-check"]');
    await check.waitForDisplayed({ timeout: 10000 });
    const controlsFitAtMinimumWindow = await browser.execute(() => {
      const checkButton = document.querySelector<HTMLElement>(
        '[data-testid="settings-update-check"]',
      );
      const installButton = document.querySelector<HTMLElement>(
        '[data-testid="settings-update-download-install"]',
      );
      if (!checkButton || !installButton) return false;
      const checkRect = checkButton.getBoundingClientRect();
      const installRect = installButton.getBoundingClientRect();
      return (
        checkRect.width > 0 &&
        installRect.width > 0 &&
        checkRect.left >= 0 &&
        installRect.left >= 0 &&
        checkRect.right <= innerWidth &&
        installRect.right <= innerWidth
      );
    });
    expect(controlsFitAtMinimumWindow).toBe(true);
    await setResolverScenario('resolver-error');
    const failedCheckCount = (await updaterCallCount('plugin:updater|check')) + 1;
    await check.click();
    await waitForUpdaterCall('plugin:updater|check', failedCheckCount);
    await browser.waitUntil(
      async () => (await $('body').getText()).includes('isolated updater resolver failed'),
      { timeout: 10000, timeoutMsg: 'Settings did not surface the isolated resolver error' },
    );

    await setResolverScenario('available');
    const availableCheckCount = (await updaterCallCount('plugin:updater|check')) + 1;
    await check.click();
    await waitForUpdaterCall('plugin:updater|check', availableCheckCount);
    await browser.waitUntil(async () => (await $('body').getText()).includes('0.3.1-r73-e2e'), {
      timeout: 10000,
      timeoutMsg: 'Settings did not render the available update version',
    });

    const install = await $('[data-testid="settings-update-download-install"]');
    const settingsInstallCount =
      (await updaterCallCount('plugin:updater|download_and_install')) + 1;
    await install.click();
    await waitForUpdaterCall('plugin:updater|download_and_install', settingsInstallCount);
    const settingsDialog = await $('[role="dialog"]');
    await settingsDialog.waitForDisplayed({ timeout: 10000 });
    await (await $('[data-testid="confirm-dialog-cancel"]')).click();
    await settingsDialog.waitForExist({ reverse: true, timeout: 10000 });
    const restartNow = await $('[data-testid="settings-update-restart-now"]');
    await restartNow.waitForDisplayed({ timeout: 10000 });
    await browser.waitUntil(
      async () =>
        await browser.execute(
          () =>
            (document.activeElement as HTMLElement | null)?.dataset.testid ===
            'settings-update-restart-now',
        ),
      { timeout: 3000, timeoutMsg: 'Cancel did not restore focus to the restart action' },
    );

    // Reload the parent to clear the component-local staged version, then
    // explicitly accept the second confirmation to request one relaunch.
    await browser.refresh();
    await openSettingsInMainWindow('general');
    const finalInstall = await $('[data-testid="settings-update-download-install"]');
    await finalInstall.waitForDisplayed({ timeout: 10000 });
    const finalInstallCount = (await updaterCallCount('plugin:updater|download_and_install')) + 1;
    await finalInstall.click();
    await waitForUpdaterCall('plugin:updater|download_and_install', finalInstallCount);
    const confirm = await $('[data-testid="confirm-dialog-ok"]');
    await confirm.waitForDisplayed({ timeout: 10000 });
    const restartCount = (await updaterCallCount('plugin:process|restart')) + 1;
    await confirm.click();
    await waitForUpdaterCall('plugin:process|restart', restartCount);
    expect((await updaterCalls()).filter((call) => call === 'plugin:process|restart')).toHaveLength(
      1,
    );
  });
});
