import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { expect, browser, $, $$ } from '@wdio/globals';
import { invokeBackend, openSettingsInMainWindow } from '../helpers.js';

const PROFILE_NAME = 'R68 Tauri synthetic profile';
const SYNTHETIC_KEY = 'r68-tauri-only-synthetic-secret';
const ENDPOINT = 'https://example.invalid/v1';
const MODEL = 'r68-fixture-model';
const RISK_WARNING_MESSAGE =
  'You are about to allow full raw query result rows to be sent to a remote public endpoint. This may leak sensitive database content. Are you sure you want to proceed?';
const stage = process.env.DATAZEN_R68_STAGE ?? 'write';
const evidenceDirectory = process.env.DATAZEN_R68_EVIDENCE_DIR;
const dataDirectory = process.env.DATAZEN_DATA_DIR;
const themeMode: 'light' | 'dark' = process.env.E2E_THEME_MODE === 'dark' ? 'dark' : 'light';

type Rect = [number, number, number, number] | null;

type DialogLayout = {
  viewport: [number, number];
  dialog: Rect;
  header: Rect;
  body: Rect;
  form: Rect;
  close: Rect;
  cancel: Rect;
  save: Rect;
  fields: Record<string, Rect>;
  bodyScrollHeight: number;
  bodyClientHeight: number;
  bodyScrollTop: number;
  focusedTestId: string | null;
};

type RiskDialogLayout = {
  viewport: [number, number];
  dialog: Rect;
  warning: Rect;
  message: Rect;
  messageText: string;
  messageTextLength: number;
  messageFontSize: string | null;
  messageLineHeight: string | null;
  close: Rect;
  cancel: Rect;
  confirm: Rect;
};

describe(`R68/R69 Settings AI profile ${themeMode} parity (React/Tauri headless)`, () => {
  it(`runs the ${stage} stage against isolated encrypted settings`, async () => {
    expect(dataDirectory).toBeTruthy();
    expect(['write', 'readback']).toContain(stage);
    const encryptedPath = path.join(dataDirectory!, 'ai_config.enc');
    await setEnglishSettings();

    if (stage === 'readback') {
      await verifyRestartReadback(encryptedPath);
      return;
    }

    expect(fs.existsSync(encryptedPath)).toBe(false);
    const metrics: {
      theme: string;
      viewports: DialogLayout[];
      scrolledViewports: DialogLayout[];
      riskCancelLayout?: RiskDialogLayout;
      cancelNoWrite?: boolean;
      riskEscapeNoWriteAndFocusReturn?: boolean;
    } = {
      theme: themeMode,
      viewports: [],
      scrolledViewports: [],
    };

    await browser.setWindowSize(960, 640);
    await openSettingsInMainWindow('ai');
    const addButton = await $('[data-testid="add-ai-model-button"]');
    await addButton.waitForDisplayed({ timeout: 10000 });
    await addButton.scrollIntoView();
    await addButton.click();

    const wideDialog = await $('[role="dialog"][aria-modal="true"]');
    await wideDialog.waitForDisplayed({ timeout: 5000 });
    const wide = await captureDialogLayout();
    assertLayout(wide, [960, 640]);
    expect(wide.focusedTestId).toBeNull();
    await browser.waitUntil(async () => isProfileNameFocused(), {
      timeout: 5000,
      timeoutMsg: 'The Add profile dialog did not focus its first form field',
    });
    metrics.viewports.push(wide);
    const wideScrolled = await scrollDialogToBottom();
    assertActionsVisible(wideScrolled);
    metrics.scrolledViewports.push(wideScrolled);

    await browser.execute(() => {
      document.querySelector<HTMLElement>('[data-testid="ai-profile-save"]')?.focus();
    });
    await dispatchKey('Tab');
    expect(await isInitialCloseFocused()).toBe(true);
    await dispatchKey('Tab', true);
    expect(await activeTestId()).toBe('ai-profile-save');
    expect(await dispatchKey('Escape')).toBe(true);
    await waitForDialogCount(0, 'Escape closes the Add dialog');
    expect(await $('[data-testid="add-ai-model-button"]').isFocused()).toBe(true);
    expect(fs.existsSync(encryptedPath)).toBe(false);

    await browser.setWindowSize(640, 640);
    await addButton.scrollIntoView();
    await addButton.click();
    const narrowDialog = await $('[role="dialog"][aria-modal="true"]');
    await narrowDialog.waitForDisplayed({ timeout: 5000 });
    const narrow = await captureDialogLayout();
    assertLayout(narrow, [640, 640]);
    metrics.viewports.push(narrow);
    const narrowScrolled = await scrollDialogToBottom();
    assertActionsVisible(narrowScrolled);
    metrics.scrolledViewports.push(narrowScrolled);

    await scrollDialogToTop();
    const draftName = await profileField('name');
    await draftName.setValue('R68 cancelled draft');
    await scrollDialogToBottom();
    await $('[data-testid="ai-profile-cancel"]').click();
    await waitForDialogCount(0, 'Cancel closes the Add dialog');
    expect(await $('[data-testid="add-ai-model-button"]').isFocused()).toBe(true);
    expect(fs.existsSync(encryptedPath)).toBe(false);
    metrics.cancelNoWrite = true;

    await browser.setWindowSize(960, 640);
    await addButton.scrollIntoView();
    await addButton.click();
    const editDialog = await $('[role="dialog"][aria-modal="true"]');
    await editDialog.waitForDisplayed({ timeout: 5000 });
    await profileField('name').then((field) => field.setValue(PROFILE_NAME));
    await profileField('apiKey').then((field) => field.setValue(SYNTHETIC_KEY));
    await profileField('endpoint').then((field) => field.setValue(ENDPOINT));
    await profileField('model').then((field) => field.setValue(MODEL));

    await clickFormButton(1);
    await clickFormButton(4);
    await scrollDialogToBottom();
    await $('[data-testid="ai-profile-save"]').click();
    const dialogsWithWarning = await $$('[role="dialog"][aria-modal="true"]');
    expect(dialogsWithWarning).toHaveLength(2);
    const riskDialog = dialogsWithWarning[1]!;
    await riskDialog
      .$('[data-testid="ai-profile-confirm-risk"]')
      .waitForDisplayed({ timeout: 5000 });
    const wideRiskLayout = await captureRiskDialogLayout();
    assertRiskDialogLayout(wideRiskLayout, [960, 640]);
    metrics.riskCancelLayout = wideRiskLayout;
    expect(fs.existsSync(encryptedPath)).toBe(false);
    expect(await isTopDialogFocused()).toBe(true);
    expect(await isTopDialogCloseFocused()).toBe(true);

    await dispatchKey('Tab', true);
    expect(await activeTestId()).toBe('ai-profile-confirm-risk');
    await dispatchKey('Tab');
    expect(await isTopDialogCloseFocused()).toBe(true);

    expect(await dispatchKey('Escape')).toBe(true);
    await waitForDialogCount(1, 'Escape closes only the high-risk warning');
    expect(await activeTestId()).toBe('ai-profile-save');
    expect(fs.existsSync(encryptedPath)).toBe(false);
    metrics.riskEscapeNoWriteAndFocusReturn = true;

    await $('[data-testid="ai-profile-save"]').click();
    await waitForDialogCount(2, 'Save reopens the high-risk warning after Escape');
    expect(fs.existsSync(encryptedPath)).toBe(false);

    const reopenedDialogs = await $$('[role="dialog"][aria-modal="true"]');
    const reopenedRiskDialog = reopenedDialogs[1]!;
    const riskButtons = await reopenedRiskDialog.$$('button');
    expect(riskButtons.length).toBeGreaterThanOrEqual(3);
    await riskButtons[1]!.click();
    await waitForDialogCount(1, 'Cancel closes only the high-risk warning');
    expect(await activeTestId()).toBe('ai-profile-save');
    expect(fs.existsSync(encryptedPath)).toBe(false);

    await scrollDialogToTop();
    await clickFormButton(2);
    await scrollDialogToBottom();
    await $('[data-testid="ai-profile-save"]').click();
    await waitForDialogCount(0, 'Save closes the Add dialog');
    const models = await $('[data-testid="ai-models-list"]');
    await models.waitForDisplayed({ timeout: 5000 });
    expect(await models.getText()).toContain(PROFILE_NAME);
    await browser.waitUntil(() => fs.existsSync(encryptedPath), {
      timeout: 10000,
      timeoutMsg: 'Tauri did not persist ai_config.enc after Save',
    });
    const ciphertext = fs.readFileSync(encryptedPath);
    expect(ciphertext.toString('latin1')).not.toContain(SYNTHETIC_KEY);
    expect(ciphertext.toString('latin1')).not.toContain(PROFILE_NAME);
    const encryptedFileSHA256 = crypto.createHash('sha256').update(ciphertext).digest('hex');

    writeEvidence({
      ...metrics,
      savedProfile: PROFILE_NAME,
      encryptedFileSHA256,
      restartReadbackPending: true,
    });
  });
});

async function verifyRestartReadback(encryptedPath: string): Promise<void> {
  expect(fs.existsSync(encryptedPath)).toBe(true);
  const ciphertext = fs.readFileSync(encryptedPath);
  const originalHash = crypto.createHash('sha256').update(ciphertext).digest('hex');
  expect(ciphertext.toString('latin1')).not.toContain(SYNTHETIC_KEY);
  expect(ciphertext.toString('latin1')).not.toContain(PROFILE_NAME);

  await browser.setWindowSize(960, 640);
  await openSettingsInMainWindow('ai');
  const models = await $('[data-testid="ai-models-list"]');
  await models.waitForDisplayed({ timeout: 10000 });
  expect(await models.getText()).toContain(PROFILE_NAME);

  const card = await $('[data-testid^="model-profile-card-"]');
  const edit = (await card.$$('button'))[1]!;
  await edit.click();
  const dialog = await $('[role="dialog"][aria-modal="true"]');
  await dialog.waitForDisplayed({ timeout: 5000 });
  expect(await (await profileField('name')).getValue()).toBe(PROFILE_NAME);
  await (await profileField('name')).setValue('R68 edit cancelled after restart');
  await dispatchKey('Escape');
  await waitForDialogCount(0, 'Escape closes the Edit dialog after restart');
  expect(await isEditButtonFocused()).toBe(true);
  expect(await models.getText()).toContain(PROFILE_NAME);
  expect(fs.readFileSync(encryptedPath).equals(ciphertext)).toBe(true);

  const cardButtons = await (await $('[data-testid^="model-profile-card-"]')).$$('button');
  const editAgain = cardButtons[1]!;
  await editAgain.click();
  const saveEditDialog = await $('[role="dialog"][aria-modal="true"]');
  await saveEditDialog.waitForDisplayed({ timeout: 5000 });
  const editedName = `${PROFILE_NAME} edited`;
  await (await profileField('name')).setValue(editedName);
  await scrollDialogToBottom();
  await $('[data-testid="ai-profile-save"]').click();
  await waitForDialogCount(0, 'Save closes the Edit dialog after restart');
  expect(await isEditButtonFocused()).toBe(true);
  expect(await $('[data-testid="ai-models-list"]').getText()).toContain(editedName);
  await browser.waitUntil(() => !fs.readFileSync(encryptedPath).equals(ciphertext), {
    timeout: 10000,
    timeoutMsg: 'Tauri did not persist the edited AI profile',
  });
  const editedCiphertext = fs.readFileSync(encryptedPath);
  expect(editedCiphertext.toString('latin1')).not.toContain(SYNTHETIC_KEY);
  expect(editedCiphertext.toString('latin1')).not.toContain(PROFILE_NAME);
  expect(editedCiphertext.toString('latin1')).not.toContain(editedName);
  const editedHash = crypto.createHash('sha256').update(editedCiphertext).digest('hex');

  await browser.setWindowSize(640, 640);
  const riskCardButtons = await (await $('[data-testid^="model-profile-card-"]')).$$('button');
  await riskCardButtons[1]!.click();
  const riskEditDialog = await $('[role="dialog"][aria-modal="true"]');
  await riskEditDialog.waitForDisplayed({ timeout: 5000 });
  await clickFormButton(1);
  await clickFormButton(4);
  await scrollDialogToBottom();
  const beforeRiskConfirm = fs.readFileSync(encryptedPath);
  await $('[data-testid="ai-profile-save"]').click();
  await waitForDialogCount(2, 'unrestricted edit opens its explicit confirmation');
  const narrowRiskLayout = await captureRiskDialogLayout();
  assertRiskDialogLayout(narrowRiskLayout, [640, 640]);
  expect(fs.readFileSync(encryptedPath).equals(beforeRiskConfirm)).toBe(true);
  await $('[data-testid="ai-profile-confirm-risk"]').click();
  await waitForDialogCount(0, 'risk confirmation saves and closes both dialogs');
  await browser.waitUntil(() => !fs.readFileSync(encryptedPath).equals(beforeRiskConfirm), {
    timeout: 10000,
    timeoutMsg: 'explicit high-risk confirmation did not persist the profile',
  });
  expect(await isEditButtonFocused()).toBe(true);
  expect(await $('[data-testid="ai-models-list"]').getText()).toContain(editedName);
  const riskConfirmedCiphertext = fs.readFileSync(encryptedPath);
  expect(riskConfirmedCiphertext.toString('latin1')).not.toContain(SYNTHETIC_KEY);
  expect(riskConfirmedCiphertext.toString('latin1')).not.toContain(editedName);
  const riskConfirmedHash = crypto
    .createHash('sha256')
    .update(riskConfirmedCiphertext)
    .digest('hex');

  writeEvidence({
    stage: 'readback',
    theme: themeMode,
    language: 'en',
    processRestartReadback: true,
    editEscapeNoWrite: true,
    editSavePersisted: true,
    riskConfirmLayout: narrowRiskLayout,
    riskConfirmWritesOnlyAfterExplicitConfirm: true,
    encryptedFileSHA256: originalHash,
    editedFileSHA256: editedHash,
    riskConfirmedFileSHA256: riskConfirmedHash,
  });
}

async function captureDialogLayout(): Promise<DialogLayout> {
  return browser.execute(() => {
    const rect = (element: Element | null): Rect => {
      if (!element) return null;
      const box = element.getBoundingClientRect();
      return [box.x, box.y, box.width, box.height].map(
        (value) => Math.round(value * 100) / 100,
      ) as Rect;
    };
    const dialog = document.querySelector<HTMLElement>('[role="dialog"][aria-modal="true"]');
    if (!dialog) throw new Error('Profile dialog did not mount');
    const children = Array.from(dialog.children);
    const header = children[0] as HTMLElement | undefined;
    const body = children[1] as HTMLElement | undefined;
    const form = dialog.querySelector<HTMLElement>('[data-testid="ai-profile-form"]');
    const textFields = Array.from(
      form?.querySelectorAll<HTMLInputElement>('input[type="text"]') ?? [],
    );
    const apiKey = form?.querySelector<HTMLInputElement>('input[type="password"]') ?? null;
    const namedFields = {
      name: textFields[0] ?? null,
      endpoint: textFields[1] ?? null,
      model: textFields[2] ?? null,
      apiKey,
    };
    return {
      viewport: [window.innerWidth, window.innerHeight],
      dialog: rect(dialog),
      header: rect(header ?? null),
      body: rect(body ?? null),
      form: rect(form),
      close: rect(header?.querySelector('button') ?? null),
      cancel: rect(dialog.querySelector('[data-testid="ai-profile-cancel"]')),
      save: rect(dialog.querySelector('[data-testid="ai-profile-save"]')),
      fields: Object.fromEntries(
        Object.entries(namedFields).map(([name, element]) => [name, rect(element)]),
      ),
      bodyScrollHeight: body?.scrollHeight ?? 0,
      bodyClientHeight: body?.clientHeight ?? 0,
      bodyScrollTop: body?.scrollTop ?? 0,
      focusedTestId: (document.activeElement as HTMLElement | null)?.dataset.testid ?? null,
    };
  });
}

async function captureRiskDialogLayout(): Promise<RiskDialogLayout> {
  return browser.execute(() => {
    const rect = (element: Element | null): Rect => {
      if (!element) return null;
      const box = element.getBoundingClientRect();
      return [box.x, box.y, box.width, box.height].map(
        (value) => Math.round(value * 100) / 100,
      ) as Rect;
    };
    const dialogs = Array.from(
      document.querySelectorAll<HTMLElement>('[role="dialog"][aria-modal="true"]'),
    );
    const dialog = dialogs.at(-1);
    if (!dialog) throw new Error('High-risk confirmation dialog did not mount');
    const header = dialog.children[0] as HTMLElement | undefined;
    const message = dialog.querySelector<HTMLElement>(
      '[data-testid="ai-profile-high-risk-message"]',
    );
    const messageStyle = message ? window.getComputedStyle(message) : null;
    return {
      viewport: [window.innerWidth, window.innerHeight],
      dialog: rect(dialog),
      warning: rect(dialog.querySelector('[data-testid="ai-profile-high-risk-warning"]')),
      message: rect(message),
      messageText: message?.textContent ?? '',
      messageTextLength: message?.textContent?.length ?? 0,
      messageFontSize: messageStyle?.fontSize ?? null,
      messageLineHeight: messageStyle?.lineHeight ?? null,
      close: rect(header?.querySelector('button') ?? null),
      cancel: rect(
        Array.from(dialog.querySelectorAll('button')).find(
          (button) =>
            button !== header?.querySelector('button') &&
            button.getAttribute('data-testid') !== 'ai-profile-confirm-risk',
        ) ?? null,
      ),
      confirm: rect(dialog.querySelector('[data-testid="ai-profile-confirm-risk"]')),
    };
  });
}

function assertLayout(layout: DialogLayout, viewport: [number, number]): void {
  expect(layout.viewport).toEqual(viewport);
  expect(layout.dialog).not.toBeNull();
  const [x, y, width, height] = layout.dialog!;
  expect(width).toBe(576);
  expect(x).toBeCloseTo((viewport[0] - width) / 2, 0);
  expect(x).toBeGreaterThanOrEqual(0);
  expect(y).toBeGreaterThanOrEqual(0);
  expect(x + width).toBeLessThanOrEqual(viewport[0]);
  expect(y + height).toBeLessThanOrEqual(viewport[1]);
  expect(layout.fields.name).not.toBeNull();
  expect(layout.fields.apiKey).not.toBeNull();
  expect(layout.fields.endpoint).not.toBeNull();
  expect(layout.fields.model).not.toBeNull();
  expect(layout.cancel).not.toBeNull();
  expect(layout.save).not.toBeNull();
  for (const button of [layout.cancel!, layout.save!]) {
    expect(button[0]).toBeGreaterThanOrEqual(x);
    expect(button[0] + button[2]).toBeLessThanOrEqual(x + width);
  }
  expect(layout.cancel![0] + layout.cancel![2]).toBeLessThanOrEqual(layout.save![0]);
  expect(layout.bodyScrollHeight).toBeGreaterThanOrEqual(layout.bodyClientHeight);
}

function assertActionsVisible(layout: DialogLayout): void {
  expect(layout.bodyScrollTop).toBeGreaterThan(0);
  const bodyBottom = layout.body![1] + layout.body![3];
  for (const button of [layout.cancel!, layout.save!]) {
    expect(button[1]).toBeGreaterThanOrEqual(layout.body![1]);
    expect(button[1] + button[3]).toBeLessThanOrEqual(bodyBottom);
  }
}

function assertRiskDialogLayout(layout: RiskDialogLayout, viewport: [number, number]): void {
  expect(layout.viewport).toEqual(viewport);
  expect(layout.dialog).not.toBeNull();
  expect(layout.warning).not.toBeNull();
  expect(layout.message).not.toBeNull();
  expect(layout.messageTextLength).toBeGreaterThan(0);
  expect(layout.messageText).toBe(RISK_WARNING_MESSAGE);
  expect(layout.messageFontSize).toBeTruthy();
  expect(layout.messageLineHeight).toBeTruthy();
  expect(layout.close).not.toBeNull();
  expect(layout.cancel).not.toBeNull();
  expect(layout.confirm).not.toBeNull();
  const [x, y, width, height] = layout.dialog!;
  const [warningX, warningY, warningWidth, warningHeight] = layout.warning!;
  const [messageX, messageY, messageWidth, messageHeight] = layout.message!;
  expect(width).toBe(448);
  expect(x).toBeCloseTo((viewport[0] - width) / 2, 0);
  expect(y).toBeGreaterThanOrEqual(0);
  expect(x + width).toBeLessThanOrEqual(viewport[0]);
  expect(y + height).toBeLessThanOrEqual(viewport[1]);
  expect(warningX).toBeGreaterThanOrEqual(x);
  expect(warningY).toBeGreaterThanOrEqual(y);
  expect(warningX + warningWidth).toBeLessThanOrEqual(x + width);
  expect(warningY + warningHeight).toBeLessThanOrEqual(y + height);
  expect(messageX).toBeGreaterThanOrEqual(warningX);
  expect(messageY).toBeGreaterThanOrEqual(warningY);
  expect(messageX + messageWidth).toBeLessThanOrEqual(warningX + warningWidth);
  expect(messageY + messageHeight).toBeLessThanOrEqual(warningY + warningHeight);
  expect(layout.cancel![0]).toBeLessThan(layout.confirm![0]);
  for (const button of [layout.cancel!, layout.confirm!]) {
    expect(button[0]).toBeGreaterThanOrEqual(x);
    expect(button[1]).toBeGreaterThanOrEqual(y);
    expect(button[0] + button[2]).toBeLessThanOrEqual(x + width);
    expect(button[1] + button[3]).toBeLessThanOrEqual(y + height);
  }
}

async function setEnglishSettings(): Promise<void> {
  const settings = await invokeBackend<Record<string, unknown>>('get_host_settings');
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
  const saved = await invokeBackend<Record<string, unknown>>('get_host_settings');
  const savedTheme =
    typeof saved.theme === 'object' && saved.theme !== null
      ? (saved.theme as Record<string, unknown>)
      : {};
  expect(saved.language).toBe('en');
  expect(savedTheme.mode).toBe(themeMode);
}

async function scrollDialogToBottom(): Promise<DialogLayout> {
  await browser.execute(() => {
    const dialog = document.querySelector<HTMLElement>('[role="dialog"][aria-modal="true"]');
    const body = dialog?.children[1] as HTMLElement | undefined;
    if (body) body.scrollTop = body.scrollHeight;
  });
  await browser.waitUntil(async () => (await captureDialogLayout()).bodyScrollTop > 0, {
    timeout: 5000,
    timeoutMsg: 'AI profile dialog body did not scroll to reveal its actions',
  });
  return captureDialogLayout();
}

async function scrollDialogToTop(): Promise<void> {
  await browser.execute(() => {
    const dialog = document.querySelector<HTMLElement>('[role="dialog"][aria-modal="true"]');
    const body = dialog?.children[1] as HTMLElement | undefined;
    if (body) body.scrollTop = 0;
  });
}

async function profileField(field: 'name' | 'apiKey' | 'endpoint' | 'model') {
  const form = await $('[data-testid="ai-profile-form"]');
  if (field === 'apiKey') return form.$('input[type="password"]');
  const textFields = await form.$$('input[type="text"]');
  const index = field === 'name' ? 0 : field === 'endpoint' ? 1 : 2;
  return textFields[index]!;
}

async function clickFormButton(index: number): Promise<void> {
  const form = await $('[data-testid="ai-profile-form"]');
  const buttons = await form.$$('button');
  const button = buttons[index];
  if (!button) throw new Error(`AI profile form button ${index} is missing`);
  await button.click();
}

async function dispatchKey(key: string, shiftKey = false): Promise<boolean> {
  return browser.execute(
    (pressedKey: string, withShift: boolean) => {
      const event = new KeyboardEvent('keydown', {
        key: pressedKey,
        shiftKey: withShift,
        bubbles: true,
        cancelable: true,
      });
      document.activeElement?.dispatchEvent(event);
      return event.defaultPrevented;
    },
    key,
    shiftKey,
  );
}

async function activeTestId(): Promise<string | null> {
  return browser.execute(
    () => (document.activeElement as HTMLElement | null)?.dataset.testid ?? null,
  );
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

async function isInitialCloseFocused(): Promise<boolean> {
  return browser.execute(() => {
    const dialog = document.querySelector<HTMLElement>('[role="dialog"][aria-modal="true"]');
    return Boolean(
      dialog &&
        dialog.contains(document.activeElement) &&
        dialog.querySelector('button') === document.activeElement,
    );
  });
}

async function isProfileNameFocused(): Promise<boolean> {
  const name = await profileField('name');
  return name.isFocused();
}

async function isTopDialogFocused(): Promise<boolean> {
  return browser.execute(() => {
    const dialogs = Array.from(
      document.querySelectorAll<HTMLElement>('[role="dialog"][aria-modal="true"]'),
    );
    return Boolean(dialogs.at(-1)?.contains(document.activeElement));
  });
}

async function isTopDialogCloseFocused(): Promise<boolean> {
  return browser.execute(() => {
    const dialogs = Array.from(
      document.querySelectorAll<HTMLElement>('[role="dialog"][aria-modal="true"]'),
    );
    const close = dialogs.at(-1)?.querySelector('button');
    return close === document.activeElement;
  });
}

async function isEditButtonFocused(): Promise<boolean> {
  return browser.execute(() => {
    const card = document.querySelector<HTMLElement>('[data-testid^="model-profile-card-"]');
    const buttons = card?.querySelectorAll('button');
    return Boolean(buttons?.[1] && buttons[1] === document.activeElement);
  });
}

function writeEvidence(value: Record<string, unknown>): void {
  if (!evidenceDirectory) return;
  fs.mkdirSync(evidenceDirectory, { recursive: true });
  fs.writeFileSync(
    path.join(evidenceDirectory, `r68-react-tauri-${stage}.json`),
    `${JSON.stringify(value, null, 2)}\n`,
    'utf8',
  );
}
