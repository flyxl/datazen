import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { expect, browser, $ } from '@wdio/globals';
import {
  clickNavigatorRefresh,
  connectBackend,
  connectSeededPgInWorkspace,
  disconnectBackend,
  executeQuery,
  injectDialogCanceled,
  injectDialogPath,
  parseQueryRows,
  resetDialogQueue,
  waitForSchemaTreeLoaded,
  closeExtraWindows,
} from '../helpers.js';
import { t } from '../i18n.js';

const RUN = Date.now().toString(36);
const TARGET_TABLE = `r34_export_target_${RUN}`;
const DECOY_TABLE = `r34_export_decoy_${RUN}`;

type Rect = [number, number, number, number];
type ExportGeometry = {
  viewport: { width: number; height: number };
  dialog: Rect;
  body: { clientHeight: number; scrollHeight: number };
  backgroundColor: string;
  footerButtons: string[];
};

async function openTargetExport(): Promise<void> {
  const opened = await browser.execute((table: string) => {
    const row = Array.from(
      document.querySelectorAll<HTMLElement>(
        '[data-testid="schema-tree-node"][data-tree-node="table"][data-item-name]',
      ),
    ).find((candidate) => candidate.dataset.itemName === table);
    if (!row) return false;
    row.focus();
    const rect = row.getBoundingClientRect();
    row.dispatchEvent(
      new MouseEvent('contextmenu', {
        bubbles: true,
        cancelable: true,
        button: 2,
        clientX: rect.left + rect.width / 2,
        clientY: rect.top + rect.height / 2,
      }),
    );
    return true;
  }, TARGET_TABLE);
  expect(opened).toBe(true);

  const menu = await $('[data-testid="web-context-menu"]');
  await menu.waitForDisplayed({ timeout: 8000 });
  const menuOrder = await browser.execute(() =>
    Array.from(
      document.querySelectorAll<HTMLElement>(
        '[data-testid="web-context-menu"] [data-testid^="web-context-item-"]',
      ),
    ).map((item) => item.dataset.testid ?? item.getAttribute('data-testid')),
  );
  expect(menuOrder).toContain('web-context-item-export');
  expect(menuOrder.indexOf('web-context-item-export')).toBeGreaterThan(
    menuOrder.indexOf('web-context-item-copy-ddl'),
  );
  await browser.execute(() => {
    (
      document.querySelector('[data-testid="web-context-item-export"]') as HTMLElement | null
    )?.click();
  });
  await $('[role="dialog"][aria-modal="true"]').waitForDisplayed({ timeout: 10000 });
}

async function setViewport(width: number, height: number): Promise<void> {
  await browser.setWindowSize(width, height);
  await browser.waitUntil(
    () =>
      browser.execute(
        (size: { width: number; height: number }) =>
          window.innerWidth === size.width && window.innerHeight === size.height,
        { width, height },
      ),
    { timeout: 5000, timeoutMsg: `WebView did not settle at ${width}x${height}` },
  );
  await browser.pause(200);
}

async function currentDialog(): Promise<ReturnType<typeof $>> {
  return $('[role="dialog"][aria-modal="true"]');
}

async function clickDialogButton(label: string): Promise<void> {
  const clicked = await browser.execute((buttonLabel: string) => {
    const dialogEl = document.querySelector('[role="dialog"][aria-modal="true"]');
    const button = Array.from(dialogEl?.querySelectorAll<HTMLButtonElement>('button') ?? []).find(
      (candidate) => candidate.textContent?.replace(/\s+/g, ' ').trim() === buttonLabel,
    );
    if (!button || button.disabled) return false;
    button.click();
    return true;
  }, label);
  expect(clicked).toBe(true);
}

async function waitForExportColumns(): Promise<void> {
  await browser.waitUntil(
    () =>
      browser.execute(
        (names: string[]) =>
          names.every((name) => document.querySelector(`[data-testid="export-column-${name}"]`)),
        ['id', 'included', 'excluded'],
      ),
    {
      timeout: 10000,
      timeoutMsg: 'Navigator export metadata did not load the target table columns',
    },
  );
}

async function selectIncludedColumn(): Promise<void> {
  await waitForExportColumns();
  await browser.execute(() => {
    (
      document.querySelector('[data-testid="export-columns-clear-all"]') as HTMLElement | null
    )?.click();
    (
      document.querySelector('[data-testid="export-column-included"]') as HTMLElement | null
    )?.click();
  });
}

async function assertReturnedFocus(): Promise<void> {
  await browser.waitUntil(
    () =>
      browser.execute((table: string) => {
        const active = document.activeElement as HTMLElement | null;
        return active?.dataset.itemName === table && active.dataset.treeNode === 'table';
      }, TARGET_TABLE),
    { timeout: 3000, timeoutMsg: 'Closing Navigator export did not return focus to its table row' },
  );
}

async function sendEscapeToDialog(): Promise<void> {
  const focusState = await browser.execute(() => {
    const dialog = document.querySelector('[role="dialog"][aria-modal="true"]');
    const active = document.activeElement as HTMLElement | null;
    return {
      insideDialog: !!dialog && !!active && dialog.contains(active),
      tagName: active?.tagName ?? null,
      testId: active?.getAttribute('data-testid') ?? null,
      role: active?.getAttribute('role') ?? null,
      label: active?.getAttribute('aria-label') ?? null,
    };
  });
  console.log(`[R34 Escape focus] ${JSON.stringify(focusState)}`);
  expect(focusState.insideDialog).toBe(true);
  await browser.keys('Escape');
}

async function readTargetRows(sessionId: string): Promise<unknown[][]> {
  return parseQueryRows(
    await executeQuery(
      sessionId,
      `SELECT id, included, excluded FROM public.${TARGET_TABLE} ORDER BY id`,
    ),
  );
}

describe('R34 Navigator table export Dark (React/Tauri headless)', () => {
  let mainWindow = '';
  let sessionId = '';
  let outputRoot = '';
  let evidenceDirectory = '';
  let targetCreated = false;
  let decoyCreated = false;
  let baselineRows: unknown[][] = [];

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    await resetDialogQueue();
    await connectSeededPgInWorkspace();
    sessionId = await connectBackend('conn_e2e_pg');
    await executeQuery(
      sessionId,
      `CREATE TABLE public.${TARGET_TABLE} (` +
        'id INTEGER PRIMARY KEY, included TEXT NOT NULL, excluded TEXT NOT NULL)',
    );
    targetCreated = true;
    await executeQuery(
      sessionId,
      `INSERT INTO public.${TARGET_TABLE} (id, included, excluded) VALUES ` +
        "(1, 'target-ada', 'target-private-a'), (2, 'target-lin', 'target-private-b')",
    );
    await executeQuery(
      sessionId,
      `CREATE TABLE public.${DECOY_TABLE} (id INTEGER PRIMARY KEY, decoy_only TEXT NOT NULL)`,
    );
    decoyCreated = true;
    await executeQuery(
      sessionId,
      `INSERT INTO public.${DECOY_TABLE} (id, decoy_only) VALUES (1, 'must-not-export')`,
    );
    baselineRows = await readTargetRows(sessionId);
    outputRoot = fs.mkdtempSync(path.join(os.tmpdir(), `datazen-r34-${RUN}-`));
    evidenceDirectory = path.join(os.tmpdir(), `datazen-r34-react-dark-${RUN}`);
    fs.mkdirSync(evidenceDirectory, { recursive: true });

    await clickNavigatorRefresh();
    await waitForSchemaTreeLoaded();
    await browser.waitUntil(
      () =>
        browser.execute(
          (table: string) =>
            Array.from(
              document.querySelectorAll<HTMLElement>(
                '[data-testid="schema-tree-node"][data-tree-node="table"][data-item-name]',
              ),
            ).some((row) => row.dataset.itemName === table),
          TARGET_TABLE,
        ),
      {
        timeout: 10000,
        timeoutMsg: 'The isolated table was not available from the real Navigator',
      },
    );
    const themeIsDark = await browser.execute(
      () =>
        document.documentElement.classList.contains('dark') ||
        document.body.classList.contains('dark'),
    );
    expect(themeIsDark).toBe(true);
  });

  afterEach(async () => {
    await resetDialogQueue().catch(() => undefined);
    await browser.keys('Escape').catch(() => undefined);
  });

  after(async () => {
    await closeExtraWindows(mainWindow).catch(() => undefined);
    await resetDialogQueue().catch(() => undefined);
    if (sessionId) {
      if (decoyCreated) {
        await executeQuery(sessionId, `DROP TABLE IF EXISTS public.${DECOY_TABLE}`).catch(
          () => undefined,
        );
      }
      if (targetCreated) {
        await executeQuery(sessionId, `DROP TABLE IF EXISTS public.${TARGET_TABLE}`).catch(
          () => undefined,
        );
      }
      await disconnectBackend(sessionId);
    }
    if (outputRoot) fs.rmSync(outputRoot, { recursive: true, force: true });
  });

  it('exports only the chosen target column through the real context menu in wide and narrow Dark layouts', async () => {
    for (const size of [
      { width: 960, height: 640 },
      { width: 700, height: 560 },
    ]) {
      await setViewport(size.width, size.height);
      await openTargetExport();
      const dialog = await currentDialog();
      const title = await dialog.getAttribute('aria-label');
      expect(title).toBe(t('common.exportData'));
      expect(await dialog.getText()).toContain(t('export.description', { table: TARGET_TABLE }));
      await waitForExportColumns();

      const columnNames = await browser.execute(() =>
        Array.from(
          document.querySelectorAll<HTMLInputElement>('[data-testid^="export-column-"]'),
        ).map((input) => input.dataset.testid?.replace('export-column-', '')),
      );
      expect(columnNames).toEqual(['id', 'included', 'excluded']);
      expect(await dialog.getText()).not.toContain('decoy_only');

      const actionOrder = await browser.execute(() =>
        ['select-all', 'clear-all', 'reset-default'].map((action) => {
          const selector = `[data-testid="export-columns-${action}"]`;
          return document.querySelector(selector)?.getAttribute('data-testid') ?? null;
        }),
      );
      expect(actionOrder).toEqual([
        'export-columns-select-all',
        'export-columns-clear-all',
        'export-columns-reset-default',
      ]);

      const scopeTrigger = await browser.execute(() => {
        const controls = Array.from(
          document.querySelectorAll<HTMLButtonElement>(
            '[role="dialog"][aria-modal="true"] button[aria-haspopup="listbox"]',
          ),
        );
        controls[1]?.click();
        return controls.length;
      });
      expect(scopeTrigger).toBe(2);
      const scopeOptions = await $$('[role="option"]');
      expect(scopeOptions).toHaveLength(1);
      expect(await scopeOptions[0]?.getText()).toContain(t('export.entireTable'));
      await browser.execute(() => {
        (document.querySelector('[role="option"]') as HTMLElement | null)?.dispatchEvent(
          new MouseEvent('mousedown', { bubbles: true }),
        );
      });

      const geometry = await browser.execute((): ExportGeometry | null => {
        const dialogEl = document.querySelector<HTMLElement>('[role="dialog"][aria-modal="true"]');
        const body = dialogEl?.children.item(1) as HTMLElement | null;
        const footer = dialogEl?.lastElementChild as HTMLElement | null;
        const rect = dialogEl?.getBoundingClientRect();
        if (!dialogEl || !body || !rect || !footer) return null;
        const footerButtons = Array.from(footer.querySelectorAll('button')).map((button) =>
          (button.textContent ?? '').replace(/\s+/g, ' ').trim(),
        );
        return {
          viewport: { width: innerWidth, height: innerHeight },
          dialog: [rect.x, rect.y, rect.width, rect.height],
          body: { clientHeight: body.clientHeight, scrollHeight: body.scrollHeight },
          backgroundColor: getComputedStyle(dialogEl).backgroundColor,
          footerButtons,
        };
      });
      expect(geometry).not.toBeNull();
      expect(geometry?.viewport).toEqual(size);
      expect(geometry?.dialog[2] ?? 0).toBeLessThanOrEqual(size.width - 32);
      expect(geometry?.dialog[3] ?? 0).toBeLessThanOrEqual(size.height - 32);
      expect(
        Math.abs((geometry?.dialog[0] ?? 0) + (geometry?.dialog[2] ?? 0) / 2 - size.width / 2),
      ).toBeLessThanOrEqual(1);
      expect(geometry?.body.clientHeight ?? 0).toBeGreaterThan(100);
      expect(geometry?.body.scrollHeight ?? 0).toBeGreaterThanOrEqual(
        geometry?.body.clientHeight ?? 0,
      );
      expect(geometry?.backgroundColor).not.toBe('rgba(0, 0, 0, 0)');
      expect(geometry?.footerButtons).toEqual([
        t('export.cancelExport'),
        t('common.cancel'),
        t('export.export'),
      ]);
      console.log(
        `[R34 React/Tauri Dark] ${size.width}x${size.height}: ${JSON.stringify(geometry)}`,
      );
      await browser.saveScreenshot(
        path.join(evidenceDirectory, `react-${size.width}x${size.height}.png`),
      );

      await selectIncludedColumn();
      expect(await dialog.getText()).toContain(t('export.willExportAllRows', { cols: 1 }));
      const afterForm = await readTargetRows(sessionId);
      expect(afterForm).toEqual(baselineRows);

      await clickDialogButton(t('common.cancel'));
      await dialog.waitForDisplayed({ reverse: true, timeout: 5000 });
      await assertReturnedFocus();
      expect(await readTargetRows(sessionId)).toEqual(baselineRows);

      await openTargetExport();
      await sendEscapeToDialog();
      const dismissed = await currentDialog();
      await dismissed.waitForDisplayed({ reverse: true, timeout: 5000 });
      await assertReturnedFocus();
      expect(await readTargetRows(sessionId)).toEqual(baselineRows);

      await openTargetExport();
      await selectIncludedColumn();
      const nativeDialog = await currentDialog();
      const cancelledPath = path.join(outputRoot, `cancelled-${size.width}.csv`);
      await resetDialogQueue();
      await injectDialogCanceled();
      await clickDialogButton(t('export.export'));
      const exportingLabel = t('export.exporting');
      await browser.waitUntil(
        () =>
          browser.execute((label: string) => {
            const dialogEl = document.querySelector('[role="dialog"][aria-modal="true"]');
            return !!dialogEl && !dialogEl.textContent?.includes(label);
          }, exportingLabel),
        {
          timeout: 10000,
          timeoutMsg: 'Native save dialog cancellation did not return to the export form',
        },
      );
      expect(fs.existsSync(cancelledPath)).toBe(false);
      expect(await readTargetRows(sessionId)).toEqual(baselineRows);

      const wrongExtension = path.join(outputRoot, `wrong-${size.width}.json`);
      await resetDialogQueue();
      await injectDialogPath(wrongExtension);
      await clickDialogButton(t('export.export'));
      await browser.waitUntil(
        async () =>
          (await nativeDialog.getText()).includes(
            'The selected file extension does not match the export format.',
          ),
        {
          timeout: 10000,
          timeoutMsg: 'Wrong extension was not reported by the real desktop export route',
        },
      );
      expect(fs.existsSync(wrongExtension)).toBe(false);
      expect(await readTargetRows(sessionId)).toEqual(baselineRows);

      const outputPath = path.join(outputRoot, `target-${size.width}.csv`);
      await resetDialogQueue();
      await injectDialogPath(outputPath);
      await clickDialogButton(t('export.export'));
      await browser.waitUntil(() => fs.existsSync(outputPath), {
        timeout: 15000,
        timeoutMsg: 'Native Rust exporter did not write the selected CSV destination',
      });
      await browser.waitUntil(
        async () => (await nativeDialog.getText()).includes(t('export.success')),
        { timeout: 10000, timeoutMsg: 'Desktop export did not show its success state' },
      );
      expect(fs.readFileSync(outputPath, 'utf8').trim().split(/\r?\n/)).toEqual([
        'included',
        'target-ada',
        'target-lin',
      ]);
      expect(fs.readFileSync(outputPath, 'utf8')).not.toContain('must-not-export');
      expect(fs.readFileSync(outputPath, 'utf8')).not.toContain('excluded');
      expect(await readTargetRows(sessionId)).toEqual(baselineRows);

      const closeButton = await nativeDialog.$(`button[aria-label="${t('common.close')}"]`);
      await closeButton.click();
      await nativeDialog.waitForDisplayed({ reverse: true, timeout: 5000 });
      await assertReturnedFocus();
    }
  });
});
