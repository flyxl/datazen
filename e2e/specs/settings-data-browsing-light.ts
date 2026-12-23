import { expect, browser, $ } from '@wdio/globals';
import { backFromSettingsInMainWindow, openSettingsInMainWindow } from '../helpers.js';

type HostSettings = Record<string, unknown> & {
  theme: { mode: string; packId: string | null };
};

const themeMode: 'light' | 'dark' = process.env.E2E_THEME_MODE === 'dark' ? 'dark' : 'light';

async function invokeBackend<T>(command: string, args: Record<string, unknown> = {}): Promise<T> {
  const result = await browser.executeAsync(
    (name: string, argsJson: string, done: (value: unknown) => void) => {
      const internals = (
        window as unknown as {
          __TAURI_INTERNALS__: {
            invoke: (commandName: string, payload: unknown) => Promise<unknown>;
          };
        }
      ).__TAURI_INTERNALS__;
      void internals
        .invoke(name, JSON.parse(argsJson) as unknown)
        .then((value: unknown) => done(value))
        .catch((cause: unknown) => done({ __error: String(cause) }));
    },
    command,
    JSON.stringify(args),
  );
  if (result && typeof result === 'object' && '__error' in result) {
    throw new Error(String((result as { __error: unknown }).__error));
  }
  return result as T;
}

async function chooseOption(triggerSelector: string, label: string): Promise<void> {
  const trigger = await $(triggerSelector);
  await trigger.scrollIntoView({ block: 'center' });
  await trigger.click();
  const listbox = await $('[data-testid="select-listbox"]');
  await listbox.waitForDisplayed({ timeout: 5000 });
  const options = await listbox.$$('[data-testid="select-option"]');
  let targetIndex = -1;
  for (let index = 0; index < options.length; index += 1) {
    if ((await options[index]?.getText())?.trim() === label) {
      targetIndex = index;
      break;
    }
  }
  if (targetIndex < 0) throw new Error(`Missing select option: ${label}`);
  await browser.execute((index: number) => {
    const option = document.querySelector<HTMLElement>(
      `[data-testid="select-option"][data-option-idx="${index}"]`,
    );
    if (!option) throw new Error(`Missing option index ${index}`);
    option.dispatchEvent(
      new MouseEvent('mousedown', { bubbles: true, cancelable: true, view: window }),
    );
  }, targetIndex);
  await browser.waitUntil(
    async () => (await $(triggerSelector).getAttribute('aria-expanded')) === 'false',
    { timeout: 5000 },
  );
}

function selectForLabel(label: string): string {
  return `//span[normalize-space()="${label}"]/../following-sibling::div//button[@aria-haspopup="listbox"]`;
}

async function setNumberInput(testId: string, value: string): Promise<void> {
  const input = await $(`[data-testid="${testId}"]`);
  await input.scrollIntoView({ block: 'center' });
  await browser.execute(
    (id: string, nextValue: string) => {
      const element = document.querySelector<HTMLInputElement>(`[data-testid="${id}"]`);
      const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set;
      if (!element || !setter) throw new Error(`Missing numeric input ${id}`);
      setter.call(element, nextValue);
      element.dispatchEvent(new Event('input', { bubbles: true }));
      element.dispatchEvent(new Event('change', { bubbles: true }));
    },
    testId,
    value,
  );
}

async function setTextInput(testId: string, value: string): Promise<void> {
  const input = await $(`[data-testid="${testId}"]`);
  await input.scrollIntoView({ block: 'center' });
  await browser.execute(
    (id: string, nextValue: string) => {
      const element = document.querySelector<HTMLInputElement>(`[data-testid="${id}"]`);
      const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set;
      if (!element || !setter) throw new Error(`Missing text input ${id}`);
      setter.call(element, nextValue);
      element.dispatchEvent(new Event('input', { bubbles: true }));
      element.dispatchEvent(new Event('change', { bubbles: true }));
    },
    testId,
    value,
  );
}

describe(`Settings Data Browsing ${themeMode} (macOS headless)`, () => {
  let originalSettings: HostSettings | undefined;

  before(async () => {
    originalSettings = await invokeBackend<HostSettings>('get_host_settings');
    await invokeBackend('save_host_settings', {
      settings: {
        ...originalSettings,
        theme: { mode: themeMode, packId: null },
        language: 'en',
        defaultPageSize: 50,
        rowCountMode: 'auto',
        rowCountEstimateThreshold: 200000,
        valuePresentation: {
          version: 1,
          renderers: {
            'datazen.timestamp': {
              enabled: false,
              options: {
                interpretation: { kind: 'native' },
                format: 'iso',
                displayTimeZone: { kind: 'local' },
              },
            },
          },
          rules: [],
          columnOverrides: {
            '["conn-1","shop","public","orders","created_at"]': { mode: 'raw' },
          },
        },
        defaultTableSort: 'primaryKeyAsc',
        gridDensity: 'standard',
        gridAlternatingRows: true,
        gridRowNumbers: true,
        gridAutoHideScrollbar: false,
        connectionPoolSize: 10,
        limitSelectResults: true,
        queryResultLimit: 1000,
        autoChartOnQuery: false,
        workflowStepResultOrder: 'desc',
      },
    });
    await browser.refresh();
    await openSettingsInMainWindow('dataBrowsing');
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

  it(`saves real browsing preferences in ${themeMode} and restores them after a WebView reload`, async () => {
    const section = await $('[data-testid="settings-section-dataBrowsing"]');
    await section.waitForDisplayed({ timeout: 10000 });
    expect(await browser.execute(() => document.documentElement.classList.contains('dark'))).toBe(
      themeMode === 'dark',
    );

    const sectionText = await section.getText();
    for (const label of [
      'Default Page Size',
      'Row count mode',
      'Estimate above this row count',
      'Default table sort',
      'Grid density',
      'Alternating row backgrounds',
      'Row numbers',
      'Auto-hide grid scrollbars',
      'Time display',
      'Enable time display',
      'Default format',
      'Display time zone',
      'Rules',
      'Connection Pool Size',
      'Limit SELECT Results',
      'Max Returned Rows',
      'Auto-switch to chart',
      'Workflow step result order',
    ]) {
      expect(sectionText).toContain(label);
    }

    await chooseOption(selectForLabel('Default Page Size'), '100 rows');
    await browser.waitUntil(
      async () => {
        const settings = await invokeBackend<HostSettings>('get_host_settings');
        return settings.defaultPageSize === 100;
      },
      { timeout: 5000 },
    );
    expect(await $('[data-testid="settings-row-count-mode"]').getText()).toContain('Automatic');

    const threshold = await $('[data-testid="settings-row-count-threshold"]');
    expect(await threshold.getValue()).toBe('200000');
    await setNumberInput('settings-row-count-threshold', '262000');
    await browser.waitUntil(
      async () => {
        const settings = await invokeBackend<HostSettings>('get_host_settings');
        return settings.rowCountEstimateThreshold === 262000;
      },
      { timeout: 5000 },
    );
    await setNumberInput('settings-row-count-threshold', '-1');
    expect((await invokeBackend<HostSettings>('get_host_settings')).rowCountEstimateThreshold).toBe(
      262000,
    );

    await chooseOption('[data-testid="settings-default-table-sort"]', 'Primary key, descending');
    await chooseOption('[data-testid="settings-grid-density"]', 'Compact');
    for (const [testId, expected] of [
      ['settings-grid-alternating-rows', 'false'],
      ['settings-grid-row-numbers', 'false'],
      ['settings-grid-auto-hide-scrollbar', 'true'],
      ['settings-auto-chart', 'true'],
    ] as const) {
      const toggle =
        testId === 'settings-auto-chart'
          ? await $('[role="switch"][aria-label="Auto-switch to chart"]')
          : await $(`[data-testid="${testId}"]`);
      if ((await toggle.getAttribute('aria-checked')) !== expected) await toggle.click();
    }

    await setNumberInput('settings-connection-pool-size', '37');
    await chooseOption(selectForLabel('Max Returned Rows'), '2,000 rows');
    await chooseOption(
      selectForLabel('Workflow step result order'),
      'Step ascending (first step first)',
    );

    const enableTimeDisplay = await $('[data-testid="value-presentation-enable"]');
    if ((await enableTimeDisplay.getAttribute('aria-checked')) !== 'true') {
      await enableTimeDisplay.click();
    }
    await chooseOption('[data-testid="value-presentation-format"]', 'ISO with time zone offset');
    await chooseOption('[data-testid="value-presentation-timezone"]', 'Specific IANA time zone');
    await setTextInput('value-presentation-iana-name', 'Asia/Shanghai');
    await $('[data-testid="value-presentation-rules-toggle"]').click();
    await $('[data-testid="value-presentation-rule-add"]').click();
    await setTextInput('value-presentation-rule-name', 'created-at-milliseconds');
    await setTextInput('value-presentation-rule-column-value', 'created_at');
    await $('[data-testid="value-presentation-rule-save"]').click();
    await $('[data-testid="value-presentation-save"]').click();

    await browser.waitUntil(
      async () => {
        const settings = await invokeBackend<HostSettings>('get_host_settings');
        const presentation = settings.valuePresentation as {
          renderers: Record<string, { enabled: boolean; options: Record<string, unknown> }>;
          rules: Array<{ name: string; match: Record<string, unknown> }>;
        };
        return (
          settings.defaultPageSize === 100 &&
          settings.rowCountEstimateThreshold === 262000 &&
          settings.defaultTableSort === 'primaryKeyDesc' &&
          settings.gridDensity === 'compact' &&
          settings.gridAlternatingRows === false &&
          settings.gridRowNumbers === false &&
          settings.gridAutoHideScrollbar === true &&
          settings.connectionPoolSize === 37 &&
          settings.limitSelectResults === true &&
          settings.queryResultLimit === 2000 &&
          settings.autoChartOnQuery === true &&
          settings.workflowStepResultOrder === 'asc' &&
          presentation.renderers['datazen.timestamp']?.enabled === true &&
          presentation.renderers['datazen.timestamp']?.options.format === 'iso-tz' &&
          JSON.stringify(presentation.renderers['datazen.timestamp']?.options.displayTimeZone) ===
            JSON.stringify({ kind: 'iana', name: 'Asia/Shanghai' }) &&
          presentation.rules.length === 1 &&
          presentation.rules[0]?.name === 'created-at-milliseconds'
        );
      },
      { timeout: 10000 },
    );

    const savedSettings = await invokeBackend<HostSettings>('get_host_settings');
    const savedPresentation = savedSettings.valuePresentation as Record<string, unknown>;
    expect(savedPresentation.columnOverrides).toEqual({
      '["conn-1","shop","public","orders","created_at"]': { mode: 'raw' },
    });

    await browser.refresh();
    await openSettingsInMainWindow('dataBrowsing');
    await $('[data-testid="settings-section-dataBrowsing"]').waitForDisplayed({ timeout: 10000 });
    expect(await $('[data-testid="settings-row-count-threshold"]').getValue()).toBe('262000');
    expect(await $('[data-testid="settings-connection-pool-size"]').getValue()).toBe('37');
    expect(await $(selectForLabel('Default Page Size')).getText()).toContain('100 rows');
    expect(await $('[data-testid="settings-row-count-mode"]').getText()).toContain('Automatic');
    expect(await $('[data-testid="settings-default-table-sort"]').getText()).toContain(
      'Primary key, descending',
    );
    expect(await $('[data-testid="settings-grid-density"]').getText()).toContain('Compact');
    expect(await $(selectForLabel('Max Returned Rows')).getText()).toContain('2,000 rows');
    expect(await $(selectForLabel('Workflow step result order')).getText()).toContain(
      'Step ascending (first step first)',
    );
    expect(
      await $('[data-testid="settings-grid-alternating-rows"]').getAttribute('aria-checked'),
    ).toBe('false');
    expect(await $('[data-testid="settings-grid-row-numbers"]').getAttribute('aria-checked')).toBe(
      'false',
    );
    expect(
      await $('[data-testid="settings-grid-auto-hide-scrollbar"]').getAttribute('aria-checked'),
    ).toBe('true');
    expect(
      await $('[role="switch"][aria-label="Auto-switch to chart"]').getAttribute('aria-checked'),
    ).toBe('true');
    expect(await $('[data-testid="value-presentation-enable"]').getAttribute('aria-checked')).toBe(
      'true',
    );
    expect(await $('[data-testid="value-presentation-format"]').getText()).toContain(
      'ISO with time zone offset',
    );
    expect(await $('[data-testid="value-presentation-timezone"]').getText()).toContain(
      'Specific IANA time zone',
    );
    expect(await $('[data-testid="value-presentation-iana-name"]').getValue()).toBe(
      'Asia/Shanghai',
    );
    await $('[data-testid="value-presentation-rules-toggle"]').click();
    expect(await $('[data-testid="value-presentation-rule-0"]').getText()).toContain(
      'created-at-milliseconds',
    );
  });
});
