import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { expect, browser, $, $$ } from '@wdio/globals';
import { invokeBackend, openSettingsInMainWindow } from '../helpers.js';

const TITLE = 'Allow more data to leave this device?';
const MESSAGE =
  'Disabling strict egress may send query result rows, file contents, and tool outputs to your configured AI provider. Only turn this off if you accept that data may leave your machine.';
const stage = process.env.DATAZEN_R70_STAGE ?? 'write';
const evidenceDirectory = process.env.DATAZEN_R70_EVIDENCE_DIR;
const dataDirectory = process.env.DATAZEN_DATA_DIR;
const themeMode: 'light' | 'dark' = process.env.E2E_THEME_MODE === 'dark' ? 'dark' : 'light';

type Rect = [number, number, number, number] | null;

type ConfirmLayout = {
  viewport: [number, number];
  dialog: Rect;
  title: Rect;
  message: Rect;
  messageText: string;
  body: Rect;
  close: Rect;
  cancel: Rect;
  confirm: Rect;
  focusedButtonIndex: number;
};

describe(`R70 Settings AI egress warning ${themeMode} (React/Tauri headless)`, () => {
  it(`runs the ${stage} stage with the real Settings → AI parent flow`, async () => {
    if (!dataDirectory) throw new Error('DATAZEN_DATA_DIR is required for isolated settings');
    if (!['write', 'readback'].includes(stage)) throw new Error(`Unknown R70 stage: ${stage}`);
    await setEnglishSettings();

    const initial = await getHostSettings();
    if (stage === 'readback') {
      expect(initial.aiStrictEgress).toBe(false);
      await writeEvidence({ stage, restartReadback: true, strictEgress: initial.aiStrictEgress });
      return;
    }

    expect(initial.aiStrictEgress).toBe(true);
    const metrics: {
      theme: 'light' | 'dark';
      locale: 'en';
      viewports: ConfirmLayout[];
      escapeNoWriteAndFocusReturn?: boolean;
      cancelNoWriteAndFocusReturn?: boolean;
      confirmPersistsFalse?: boolean;
    } = { theme: themeMode, locale: 'en', viewports: [] };

    await browser.setWindowSize(960, 640);
    await openSettingsInMainWindow('ai');
    const toggle = await getEgressToggle();
    await expect(toggle).toHaveAttribute('aria-checked', 'true');
    await toggle.scrollIntoView();
    await toggle.click();

    const wideDialog = await getWarningDialog();
    const wide = await captureLayout();
    assertLayout(wide, [960, 640]);
    expect(wideDialog).toHaveAttribute('aria-label', TITLE);
    expect(wide.messageText).toBe(MESSAGE);
    expect(wide.focusedButtonIndex).toBe(0);
    metrics.viewports.push(wide);

    await dispatchKey('Tab', true);
    expect(await focusedButtonIndex()).toBe(2);
    await dispatchKey('Tab');
    expect(await focusedButtonIndex()).toBe(0);
    await dispatchKey('Escape');
    await waitForDialogCount(0, 'Escape closes the egress warning');
    expect(await (await getEgressToggle()).isFocused()).toBe(true);
    expect((await getHostSettings()).aiStrictEgress).toBe(true);
    metrics.escapeNoWriteAndFocusReturn = true;

    await browser.setWindowSize(640, 640);
    const narrowToggle = await getEgressToggle();
    await narrowToggle.scrollIntoView();
    await narrowToggle.click();
    const narrow = await captureLayout();
    assertLayout(narrow, [640, 640]);
    metrics.viewports.push(narrow);
    await $('[data-testid="confirm-dialog-cancel"]').click();
    await waitForDialogCount(0, 'Cancel closes the egress warning');
    expect(await (await getEgressToggle()).isFocused()).toBe(true);
    expect((await getHostSettings()).aiStrictEgress).toBe(true);
    metrics.cancelNoWriteAndFocusReturn = true;

    await browser.setWindowSize(960, 640);
    const confirmToggle = await getEgressToggle();
    await confirmToggle.scrollIntoView();
    await confirmToggle.click();
    await getWarningDialog();
    await $('[data-testid="confirm-dialog-ok"]').click();
    await waitForDialogCount(0, 'Confirm closes the egress warning');
    expect(await (await getEgressToggle()).isFocused()).toBe(true);
    await browser.waitUntil(async () => (await getHostSettings()).aiStrictEgress === false, {
      timeout: 5000,
      timeoutMsg: 'Confirmed relaxed egress was not persisted',
    });
    await expect(await getEgressToggle()).toHaveAttribute('aria-checked', 'false');
    metrics.confirmPersistsFalse = true;

    const savedSettings = path.join(dataDirectory, 'settings.json');
    if (!fs.existsSync(savedSettings)) throw new Error('Isolated settings file was not created');
    await writeEvidence({
      ...metrics,
      stage,
      persistedSettingsSHA256: crypto
        .createHash('sha256')
        .update(fs.readFileSync(savedSettings))
        .digest('hex'),
    });
  });
});

async function getHostSettings(): Promise<Record<string, unknown>> {
  return invokeBackend<Record<string, unknown>>('get_host_settings');
}

async function setEnglishSettings(): Promise<void> {
  const settings = await getHostSettings();
  const currentTheme =
    typeof settings.theme === 'object' && settings.theme !== null
      ? (settings.theme as Record<string, unknown>)
      : {};
  await invokeBackend('save_host_settings', {
    settings: {
      ...settings,
      language: 'en',
      theme: { ...currentTheme, mode: themeMode, packId: null },
    },
  });
  const saved = await getHostSettings();
  const savedTheme =
    typeof saved.theme === 'object' && saved.theme !== null
      ? (saved.theme as Record<string, unknown>)
      : {};
  expect(saved.language).toBe('en');
  expect(savedTheme.mode).toBe(themeMode);
}

async function getEgressToggle() {
  const toggle = await $('button[role="switch"][aria-label="Strict AI egress (recommended)"]');
  await toggle.waitForDisplayed({ timeout: 10000 });
  return toggle;
}

async function getWarningDialog() {
  const dialog = await $('[role="dialog"][aria-modal="true"]');
  await dialog.waitForDisplayed({ timeout: 5000 });
  return dialog;
}

async function captureLayout(): Promise<ConfirmLayout> {
  return browser.execute(() => {
    const rect = (element: Element | null): Rect => {
      if (!element) return null;
      const box = element.getBoundingClientRect();
      return [box.x, box.y, box.width, box.height].map(
        (value) => Math.round(value * 100) / 100,
      ) as Rect;
    };
    const dialog = document.querySelector<HTMLElement>('[role="dialog"][aria-modal="true"]');
    if (!dialog) throw new Error('Egress warning dialog did not mount');
    const buttons = Array.from(dialog.querySelectorAll<HTMLButtonElement>('button'));
    const titleId = dialog.getAttribute('aria-labelledby');
    const title = titleId ? document.getElementById(titleId) : null;
    const message = dialog.querySelector<HTMLElement>('p');
    const body = dialog.children[1] as HTMLElement | undefined;
    return {
      viewport: [window.innerWidth, window.innerHeight],
      dialog: rect(dialog),
      title: rect(title),
      message: rect(message),
      messageText: message?.textContent?.trim() ?? '',
      body: rect(body ?? null),
      close: rect(buttons[0] ?? null),
      cancel: rect(dialog.querySelector('[data-testid="confirm-dialog-cancel"]')),
      confirm: rect(dialog.querySelector('[data-testid="confirm-dialog-ok"]')),
      focusedButtonIndex: buttons.findIndex((button) => button === document.activeElement),
    };
  });
}

function assertLayout(layout: ConfirmLayout, viewport: [number, number]): void {
  expect(layout.viewport).toEqual(viewport);
  if (
    !layout.dialog ||
    !layout.title ||
    !layout.message ||
    !layout.body ||
    !layout.cancel ||
    !layout.confirm
  ) {
    throw new Error('Egress warning layout is missing a required region or action');
  }
  const [viewportWidth, viewportHeight] = viewport;
  const [x, y, width, height] = layout.dialog;
  expect(x).toBeGreaterThanOrEqual(0);
  expect(y).toBeGreaterThanOrEqual(0);
  expect(x + width).toBeLessThanOrEqual(viewportWidth);
  expect(y + height).toBeLessThanOrEqual(viewportHeight);
  expect(Math.abs(x + width / 2 - viewportWidth / 2)).toBeLessThanOrEqual(1);
  expect(Math.abs(y + height / 2 - viewportHeight / 2)).toBeLessThanOrEqual(1);
  for (const region of [layout.title, layout.message, layout.body, layout.cancel, layout.confirm]) {
    expect(region[0]).toBeGreaterThanOrEqual(x);
    expect(region[1]).toBeGreaterThanOrEqual(y);
    expect(region[0] + region[2]).toBeLessThanOrEqual(x + width);
    expect(region[1] + region[3]).toBeLessThanOrEqual(y + height);
  }
  expect(layout.cancel[0]).toBeLessThan(layout.confirm[0]);
}

async function dispatchKey(key: string, shiftKey = false): Promise<void> {
  await browser.execute(
    (pressedKey: string, withShift: boolean) => {
      const event = new KeyboardEvent('keydown', {
        key: pressedKey,
        shiftKey: withShift,
        bubbles: true,
        cancelable: true,
      });
      document.activeElement?.dispatchEvent(event);
    },
    key,
    shiftKey,
  );
}

async function focusedButtonIndex(): Promise<number> {
  return browser.execute(() => {
    const dialog = document.querySelector<HTMLElement>('[role="dialog"][aria-modal="true"]');
    const buttons = Array.from(dialog?.querySelectorAll<HTMLButtonElement>('button') ?? []);
    return buttons.findIndex((button) => button === document.activeElement);
  });
}

async function waitForDialogCount(count: number, description: string): Promise<void> {
  await browser.waitUntil(
    async () => (await $$('[role="dialog"][aria-modal="true"]')).length === count,
    {
      timeout: 10000,
      timeoutMsg: description,
    },
  );
}

async function writeEvidence(metrics: Record<string, unknown>): Promise<void> {
  if (!evidenceDirectory) return;
  fs.mkdirSync(evidenceDirectory, { recursive: true });
  fs.writeFileSync(
    path.join(evidenceDirectory, `r70-react-tauri-${stage}.json`),
    `${JSON.stringify(metrics, null, 2)}\n`,
    'utf8',
  );
}
