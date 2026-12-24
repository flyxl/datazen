/**
 * React/Tauri Data Sync execution outcomes against the disposable PostgreSQL
 * pair selected by E2E_PG_*.
 */
import { expect, browser, $ } from '@wdio/globals';
import { execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { closeExtraWindows, invokeBackend } from '../helpers.js';
import {
  advanceDataSyncToPreview,
  cleanupFixture,
  createFixture,
  openDataSyncWindow,
  runCompare,
  saveFixtureConnections,
  seedFixtureTable,
  selectFixtureEndpoints,
  type SyncJourneyFixture,
} from './journeys/dataSyncJourneyHelpers.js';

type TriggerFixture = { functionName: string; sequenceName: string };

const resultTimeout = 120_000;
const dataSyncThemeMode: 'light' | 'dark' =
  process.env.E2E_THEME_MODE === 'dark' ? 'dark' : 'light';
const dataSyncBackButtonColor =
  dataSyncThemeMode === 'dark' ? 'rgb(139, 148, 167)' : 'rgb(88, 112, 141)';
let captureRun = 0;

describe('React/Tauri PostgreSQL Data Sync outcomes', () => {
  let mainWindow: string;
  let fixture: SyncJourneyFixture | undefined;
  let trigger: TriggerFixture | undefined;
  let captureDir: string | undefined;

  async function captureStage(stage: string) {
    if (!captureDir) return;
    await browser.execute(() => {
      const id = 'datazen-e2e-settled-data-sync-styles';
      if (document.getElementById(id)) return;
      const style = document.createElement('style');
      style.id = id;
      style.textContent =
        '[data-testid^="data-sync-"], [data-testid^="data-sync-"] * {' +
        ' transition: none !important; animation: none !important; }';
      document.head.appendChild(style);
    });
    await browser.saveScreenshot(join(captureDir, `${stage}.png`));
    const snapshot = await browser.execute(() => {
      const rect = (element: Element | null): number[] | null => {
        if (!element) return null;
        const box = element.getBoundingClientRect();
        return [box.x, box.y, box.width, box.height];
      };
      return {
        viewport: [innerWidth, innerHeight],
        mappingChrome: (() => {
          const step = document.querySelector<HTMLElement>(
            '[data-testid="data-sync-objects-step"]',
          );
          const panel = step?.firstElementChild ?? null;
          const titleRow = panel?.children.item(0) ?? null;
          const table = panel?.children.item(1) ?? null;
          const header = table?.firstElementChild ?? null;
          const incompatibleRow = Array.from(
            document.querySelectorAll<HTMLElement>('[data-testid="data-sync-mapping-row"]'),
          ).find((row) => (row.innerText ?? '').includes('Schema Diff'));
          const reason = incompatibleRow?.children.item(1) ?? null;
          const hint = panel?.children.item(2) ?? null;
          return {
            step: rect(step),
            panel: rect(panel),
            titleRow: rect(titleRow),
            table: rect(table),
            header: rect(header),
            incompatibleRow: rect(incompatibleRow ?? null),
            reason: rect(reason),
            hint: rect(hint),
          };
        })(),
        elements: Array.from(
          document.querySelectorAll<HTMLElement>('[data-testid^="data-sync-"]'),
        ).map((element) => ({
          testId: element.getAttribute('data-testid'),
          text: (element.innerText ?? element.textContent ?? '').trim().slice(0, 120),
          rect: rect(element),
          display: getComputedStyle(element).display,
          visibility: getComputedStyle(element).visibility,
          disabled:
            element instanceof HTMLButtonElement || element instanceof HTMLInputElement
              ? element.disabled
              : undefined,
          opacity: getComputedStyle(element).opacity,
          color: getComputedStyle(element).color,
          backgroundColor: getComputedStyle(element).backgroundColor,
        })),
        mappingCheckboxes: Array.from(
          document.querySelectorAll<HTMLInputElement>(
            '[data-testid="data-sync-mapping-row"] input[type="checkbox"]',
          ),
        ).map((checkbox) => ({
          checked: checkbox.checked,
          disabled: checkbox.disabled,
          accentColor: getComputedStyle(checkbox).accentColor,
          rect: rect(checkbox),
          opacity: getComputedStyle(checkbox).opacity,
        })),
        mappingActions: Array.from(
          document.querySelectorAll<HTMLElement>('[data-testid="data-sync-mapping-row"]'),
        ).map((row) => ({
          text: (row.innerText ?? '').trim().slice(0, 120),
          rect: rect(row),
          reason: row.children.item(1)
            ? {
                text: (row.children.item(1)?.textContent ?? '').trim(),
                rect: rect(row.children.item(1)),
              }
            : null,
          buttons: Array.from(row.querySelectorAll<HTMLButtonElement>('button')).map((button) => ({
            text: (button.innerText ?? button.textContent ?? '').trim(),
            rect: rect(button),
          })),
        })),
      };
    });
    writeFileSync(join(captureDir, `${stage}.json`), JSON.stringify(snapshot, null, 2));
    console.log(`Data Sync parity stage captured: ${stage} -> ${captureDir}`);
  }

  function psql(database: string, sql: string): string {
    return execFileSync(
      'psql',
      [
        '-h',
        process.env.E2E_PG_HOST || '127.0.0.1',
        '-p',
        process.env.E2E_PG_PORT || '5432',
        '-U',
        process.env.E2E_PG_USER || 'postgres',
        '-d',
        database,
        '-v',
        'ON_ERROR_STOP=1',
        '-At',
        '-c',
        sql,
      ],
      {
        encoding: 'utf8',
        env: { ...process.env, PGPASSWORD: process.env.E2E_PG_PASSWORD || '' },
      },
    ).trim();
  }

  async function installTrigger(
    operation: 'INSERT' | 'UPDATE',
    condition: string,
    body: string,
  ): Promise<TriggerFixture> {
    if (!fixture) throw new Error('PostgreSQL fixture was not initialized');
    const tableName = fixture.table;
    const suffix = tableName;
    const sequenceName = `${suffix}_attempted`;
    const functionName = `${suffix}_outcome`;
    const triggerName = `${suffix}_outcome_trigger`;
    const created = { functionName, sequenceName };
    trigger = created;
    psql(fixture.tgtDatabase, `CREATE SEQUENCE public.${sequenceName}`);
    psql(
      fixture.tgtDatabase,
      `CREATE FUNCTION public.${functionName}() RETURNS trigger LANGUAGE plpgsql AS $$
       BEGIN
         IF ${condition} THEN
           PERFORM nextval('public.${sequenceName}');
           ${body}
         END IF;
         RETURN NEW;
       END $$`,
    );
    psql(
      fixture.tgtDatabase,
      `CREATE TRIGGER ${triggerName} BEFORE ${operation} ON public.${tableName}
       FOR EACH ROW EXECUTE FUNCTION public.${functionName}()`,
    );
    return created;
  }

  async function openReviewedPlan() {
    if (!fixture) throw new Error('PostgreSQL fixture was not initialized');
    await openDataSyncWindow();
    await browser.setWindowSize(1000, 700);
    await browser.waitUntil(
      () => browser.execute(() => innerWidth === 1000 && innerHeight === 700),
      { timeoutMsg: 'Data Sync child did not reach the parity viewport' },
    );
    await selectFixtureEndpoints(fixture);
    await captureStage('endpoints');
    await runCompare(fixture, captureStage);
    await advanceDataSyncToPreview();
    await $('[data-testid="data-sync-preview"]').waitForDisplayed({ timeout: 15_000 });
    await browser.waitUntil(
      () =>
        browser.execute(
          () =>
            (
              document.querySelector('[data-testid="data-sync-preview"] pre')?.textContent ?? ''
            ).trim().length > 0,
        ),
      {
        timeout: 15_000,
        timeoutMsg: 'Data Sync SQL preview did not finish rendering',
      },
    );
    await captureStage('preview');
  }

  async function logResultGeometry(outcome: string) {
    const geometry = await browser.execute((activeOutcome: string) => {
      const rect = (element: Element | null): number[] | null => {
        if (!element) return null;
        const box = element.getBoundingClientRect();
        return [box.x, box.y, box.width, box.height];
      };
      const byTestId = (id: string) => document.querySelector(`[data-testid="${id}"]`);
      const root = byTestId('data-sync-window');
      const step = byTestId('data-sync-step-result');
      const stepper = step?.closest('div.border-b') ?? null;
      const content = stepper?.nextElementSibling ?? null;
      const navigation = content?.nextElementSibling ?? null;
      const result = byTestId('data-sync-result');
      const summary = byTestId('data-sync-summary');
      const boxWithText = (element: Element) => ({
        text: element.textContent?.trim() ?? '',
        rect: rect(element),
      });
      return {
        outcome: activeOutcome,
        viewport: [innerWidth, innerHeight],
        root: rect(root),
        chrome: rect(root?.firstElementChild ?? null),
        jobHistory: rect(byTestId('data-sync-job-history')),
        stepper: rect(stepper),
        content: rect(content),
        result: rect(result),
        resultText: result?.textContent?.trim() ?? '',
        summary: rect(summary),
        summaryItems: summary ? Array.from(summary.children).map(boxWithText) : [],
        resultActions: [
          'data-sync-re-compare',
          'data-sync-copy-report',
          'data-sync-explain-diff',
        ].map((id) => ({ id, rect: rect(byTestId(id)) })),
        status: rect(byTestId('data-sync-execute-done')),
        navigation: rect(navigation),
        statusBar: rect(navigation?.nextElementSibling ?? null),
      };
    }, outcome);
    console.log(`Data Sync ${outcome} result geometry: ${JSON.stringify(geometry)}`);
  }

  async function executeToResult() {
    const start = await $('[data-testid="data-sync-start"]');
    await start.waitForClickable({ timeout: 15_000 });
    await start.click();
    await browser.waitUntil(
      async () => {
        const state = await $('[data-testid="data-sync-window"]').getAttribute('data-sync-state');
        const cancelVisible = await $('[data-testid="data-sync-cancel"]')
          .isDisplayed()
          .catch(() => false);
        return state === 'done' && !cancelVisible;
      },
      { timeout: resultTimeout, timeoutMsg: 'Data Sync did not reach its execution result' },
    );
    await $('[data-testid="data-sync-result"]').waitForDisplayed({ timeout: 15_000 });
  }

  async function readTargetRows() {
    if (!fixture) throw new Error('PostgreSQL fixture was not initialized');
    return psql(
      fixture.tgtDatabase,
      `SELECT id::text || '|' || name FROM public.${fixture.table} ORDER BY id`,
    ).split('\n');
  }

  async function waitForAttemptedTrigger(sequenceName: string) {
    await browser.waitUntil(
      async () => {
        try {
          if (!fixture) return false;
          return psql(fixture.tgtDatabase, `SELECT last_value FROM public.${sequenceName}`) === '1';
        } catch {
          return false;
        }
      },
      { timeout: 20_000, interval: 300, timeoutMsg: 'target trigger did not start' },
    );
  }

  beforeEach(async () => {
    mainWindow = await browser.getWindowHandle();
    await browser.switchToWindow(mainWindow);
    await browser.url('tauri://localhost/');
    await $('[data-testid="workspace-nav-databases"]').waitForDisplayed({ timeout: 15_000 });
    const settings = await invokeBackend<Record<string, unknown>>('get_host_settings');
    const theme =
      typeof settings.theme === 'object' && settings.theme !== null
        ? (settings.theme as Record<string, unknown>)
        : {};
    await invokeBackend('save_host_settings', {
      settings: { ...settings, language: 'en', theme: { ...theme, mode: dataSyncThemeMode } },
    });
    await browser.pause(350);
    fixture = createFixture('postgresql', `out_${Date.now().toString(36)}`);
    trigger = undefined;
    await saveFixtureConnections(fixture);
    await seedFixtureTable(fixture);
    const captureRoot = process.env.DATAZEN_SYNC_PARITY_DIR;
    captureDir = captureRoot
      ? join(resolve(captureRoot), `react-${String(++captureRun).padStart(2, '0')}`)
      : undefined;
    if (captureDir) mkdirSync(captureDir, { recursive: true });
  });

  afterEach(async () => {
    await closeExtraWindows(mainWindow);
    await browser.switchToWindow(mainWindow);
    await browser.url('tauri://localhost/');
    if (fixture && trigger) {
      try {
        psql(
          fixture.tgtDatabase,
          `DROP FUNCTION IF EXISTS public.${trigger.functionName}() CASCADE`,
        );
        psql(fixture.tgtDatabase, `DROP SEQUENCE IF EXISTS public.${trigger.sequenceName}`);
      } catch {
        // The table is isolated and cleanupFixture below still removes it.
      }
    }
    await cleanupFixture(fixture);
    fixture = undefined;
    trigger = undefined;
    captureDir = undefined;
  });

  it('applies the reviewed update and insert, then verifies PostgreSQL independently', async () => {
    await openReviewedPlan();
    await executeToResult();
    await captureStage('result-success');
    await logResultGeometry('success');

    const result = await $('[data-testid="data-sync-execute-done"]');
    expect(await result.getText()).not.toBe('');
    expect(await readTargetRows()).toEqual(['1|a', '2|B-new', '3|c', '4|d', '5|e']);
    const history = await $('[data-testid="data-sync-job-history"]');
    await browser.waitUntil(async () => (await history.getText()).includes('succeeded'), {
      timeout: 15_000,
      timeoutMsg: 'successful Data Sync job receipt was not shown',
    });
  });

  it('keeps incompatible migration actions in the fixed mapping gutter', async () => {
    if (!fixture) throw new Error('PostgreSQL fixture was not initialized');
    const incompatibleTable = `${fixture.table}_no_pk`;
    let sourceProductCreated = false;
    try {
      if (psql(fixture.srcDatabase, "SELECT to_regclass('public.product') IS NULL") !== 't') {
        throw new Error('Data Sync source fixture unexpectedly already has public.product');
      }
      sourceProductCreated = true;
      psql(
        fixture.srcDatabase,
        `CREATE TABLE public.product (id SERIAL, name TEXT NOT NULL DEFAULT 'item', status TEXT NOT NULL);
         INSERT INTO public.product (name, status) VALUES
           ('Widget', 'active'), ('Gadget', 'active'), ('Thing', 'pending'), ('Gizmo', 'inactive')`,
      );
      for (const database of [fixture.srcDatabase, fixture.tgtDatabase]) {
        psql(
          database,
          `DROP TABLE IF EXISTS public.${incompatibleTable}; CREATE TABLE public.${incompatibleTable} (value text NOT NULL)`,
        );
      }

      await openDataSyncWindow();
      await browser.setWindowSize(1000, 700);
      await browser.waitUntil(
        () => browser.execute(() => innerWidth === 1000 && innerHeight === 700),
        { timeoutMsg: 'Data Sync child did not reach the Light parity viewport' },
      );
      await selectFixtureEndpoints(fixture);
      let objectControlState:
        | {
            back: { disabled: boolean; color: string; opacity: string } | null;
            next: { disabled: boolean; backgroundColor: string; opacity: string } | null;
            checkboxes: Array<{
              rowText: string;
              checked: boolean;
              disabled: boolean;
              accentColor: string;
              rect: number[] | null;
              opacity: string;
            }>;
          }
        | undefined;
      const captured: Array<{
        actionGutter: number[];
        buttons: Array<{ text: string; rect: number[] }>;
        panel: number[];
        table: number[];
        header: number[];
        row: number[];
        reason: number[];
        statusOffset: number;
      }> = [];
      await runCompare(fixture, async (stage) => {
        await captureStage(stage);
        if (stage !== 'objects') return;
        objectControlState = await browser.execute(() => {
          const button = (testId: string) => {
            const element = document.querySelector<HTMLButtonElement>(`[data-testid="${testId}"]`);
            if (!element) return null;
            const style = getComputedStyle(element);
            return {
              disabled: element.disabled,
              color: style.color,
              backgroundColor: style.backgroundColor,
              opacity: style.opacity,
            };
          };
          const rect = (element: Element): number[] => {
            const box = element.getBoundingClientRect();
            return [box.x, box.y, box.width, box.height];
          };
          return {
            back: button('data-sync-back'),
            next: button('data-sync-next'),
            checkboxes: Array.from(
              document.querySelectorAll<HTMLInputElement>(
                '[data-testid="data-sync-mapping-row"] input[type="checkbox"]',
              ),
            ).map((checkbox) => {
              const row = checkbox.closest<HTMLElement>('[data-testid="data-sync-mapping-row"]');
              return {
                rowText: (row?.innerText ?? '').trim(),
                checked: checkbox.checked,
                disabled: checkbox.disabled,
                accentColor: getComputedStyle(checkbox).accentColor,
                rect: rect(checkbox),
                opacity: getComputedStyle(checkbox).opacity,
              };
            }),
          };
        });
        const geometry = await browser.execute((tableName: string) => {
          const rect = (element: Element | null): number[] | null => {
            if (!element) return null;
            const box = element.getBoundingClientRect();
            return [box.x, box.y, box.width, box.height];
          };
          const jobHistory = rect(document.querySelector('[data-testid="data-sync-job-history"]'));
          const row = Array.from(
            document.querySelectorAll<HTMLElement>('[data-testid="data-sync-mapping-row"]'),
          ).find((candidate) => candidate.dataset.sourceTable === tableName);
          const buttons = Array.from(row?.querySelectorAll<HTMLButtonElement>('button') ?? []);
          const actionGutter = rect(buttons[0]?.parentElement ?? null);
          const step = document.querySelector<HTMLElement>(
            '[data-testid="data-sync-objects-step"]',
          );
          const panel = step?.firstElementChild ?? null;
          const table = panel?.children.item(1) ?? null;
          const header = table?.firstElementChild ?? null;
          const panelRect = rect(panel);
          const tableRect = rect(table);
          const headerRect = rect(header);
          const rowRect = rect(row ?? null);
          const reasonRect = rect(row?.children.item(1) ?? null);
          const buttonRects = buttons.map((button) => ({
            text: (button.innerText ?? button.textContent ?? '').trim(),
            rect: rect(button),
          }));
          if (
            !actionGutter ||
            !panelRect ||
            !tableRect ||
            !headerRect ||
            !rowRect ||
            !reasonRect ||
            buttonRects.length !== 2 ||
            buttonRects.some((button) => !button.rect)
          ) {
            return null;
          }
          return {
            actionGutter,
            buttons: buttonRects.map((button) => ({ text: button.text, rect: button.rect ?? [] })),
            panel: panelRect,
            table: tableRect,
            header: headerRect,
            row: rowRect,
            reason: reasonRect,
            statusOffset: jobHistory?.[3] ?? 0,
          };
        }, incompatibleTable);
        if (geometry) captured.push(geometry);
      });

      const geometry = captured[0];
      if (!geometry) throw new Error('incompatible row action geometry was not captured');
      if (!objectControlState?.back || !objectControlState.next) {
        throw new Error('Data Sync Objects controls were not captured');
      }
      const matchedCheckbox = objectControlState.checkboxes.find((checkbox) =>
        checkbox.rowText.startsWith(`${fixture!.table}\n`),
      );
      const incompatibleCheckbox = objectControlState.checkboxes.find((checkbox) =>
        checkbox.rowText.startsWith(`${incompatibleTable}\n`),
      );
      const productCheckbox = objectControlState.checkboxes.find((checkbox) =>
        checkbox.rowText.startsWith('product\n'),
      );
      expect(matchedCheckbox).toBeDefined();
      expect(incompatibleCheckbox).toBeDefined();
      expect(productCheckbox).toBeDefined();
      expect(objectControlState.back.disabled).toBe(false);
      expect(objectControlState.back.color).toBe(dataSyncBackButtonColor);
      expect(objectControlState.back.opacity).toBe('1');
      expect(objectControlState.next.disabled).toBe(false);
      expect(objectControlState.next.backgroundColor).toBe('rgb(79, 195, 247)');
      expect(objectControlState.next.opacity).toBe('1');
      expect(matchedCheckbox).toMatchObject({
        checked: true,
        disabled: false,
        accentColor: 'rgb(79, 195, 247)',
        opacity: '1',
      });
      expect(matchedCheckbox?.rect?.[2]).toBeCloseTo(14, 0);
      expect(matchedCheckbox?.rect?.[3]).toBeCloseTo(14, 0);
      expect(incompatibleCheckbox).toMatchObject({ checked: true, disabled: true });
      expect(productCheckbox).toMatchObject({ checked: true, disabled: true });
      expect(geometry.actionGutter[2]).toBeCloseTo(96, 0);
      expect(geometry.buttons.map((button) => button.text)).toEqual([
        'Schema Diff',
        'Data Transfer',
      ]);
      expect(geometry.buttons[0]?.rect[2]).toBeGreaterThanOrEqual(55);
      expect(geometry.buttons[0]?.rect[2]).toBeLessThanOrEqual(57);
      expect(geometry.buttons[1]?.rect[2]).toBeGreaterThanOrEqual(57);
      expect(geometry.buttons[1]?.rect[2]).toBeLessThanOrEqual(59);
      expect(geometry.buttons[0]?.rect[3]).toBe(28);
      expect(geometry.buttons[1]?.rect[3]).toBe(28);
      expect(geometry.buttons[1]!.rect[0] + geometry.buttons[1]!.rect[2]).toBeCloseTo(
        geometry.actionGutter[0] + geometry.actionGutter[2],
        0,
      );
      for (const [actual, expected] of [
        [geometry.panel, [24, 113 + geometry.statusOffset, 952, 209]],
        [geometry.table, [40, 145 + geometry.statusOffset, 920, 144]],
        [geometry.header, [41, 146 + geometry.statusOffset, 909, 28]],
        [geometry.row, [41, 215 + geometry.statusOffset, 909, 57]],
        [geometry.reason, [89, 250 + geometry.statusOffset, 849, 16]],
      ] as const) {
        actual.forEach((value, index) => expect(value).toBeCloseTo(expected[index] ?? value, 0));
      }
    } finally {
      for (const database of [fixture.srcDatabase, fixture.tgtDatabase]) {
        psql(database, `DROP TABLE IF EXISTS public.${incompatibleTable}`);
      }
      if (sourceProductCreated) psql(fixture.srcDatabase, 'DROP TABLE IF EXISTS public.product');
    }
  });

  it('rolls back the update batch when a later row is rejected by PostgreSQL', async () => {
    if (!fixture) throw new Error('PostgreSQL fixture was not initialized');
    psql(fixture.srcDatabase, `UPDATE public.${fixture.table} SET name = 'A-new' WHERE id = 1`);
    psql(
      fixture.tgtDatabase,
      `UPDATE public.${fixture.table} SET name = 'target-first' WHERE id = 1`,
    );
    await installTrigger(
      'UPDATE',
      'NEW.id = 2',
      "RAISE EXCEPTION 'rune React sync fixture rejection';",
    );
    await openReviewedPlan();
    await executeToResult();
    await captureStage('result-rollback');
    await logResultGeometry('rolled-back failure');

    const history = await $('[data-testid="data-sync-job-history"]');
    await browser.waitUntil(async () => (await history.getText()).includes('failed'), {
      timeout: 15_000,
      timeoutMsg: 'failed Data Sync job receipt was not shown',
    });
    expect(await readTargetRows()).toEqual(['1|target-first', '2|b', '3|c']);
    expect(
      psql(fixture.tgtDatabase, `SELECT last_value FROM public.${trigger!.sequenceName}`),
    ).toBe('1');
    const result = await $('[data-testid="data-sync-execute-done"]');
    expect(await result.getText()).toContain('Execution was rolled back');
  });

  it('reports a partial result when a later insert batch fails after an update committed', async () => {
    if (!fixture) throw new Error('PostgreSQL fixture was not initialized');
    await installTrigger(
      'INSERT',
      'NEW.id = 4',
      "RAISE EXCEPTION 'rune React sync fixture rejection';",
    );
    await openReviewedPlan();
    await executeToResult();
    await captureStage('result-partial');
    await logResultGeometry('partial failure');

    const history = await $('[data-testid="data-sync-job-history"]');
    await browser.waitUntil(async () => (await history.getText()).includes('failed'), {
      timeout: 15_000,
      timeoutMsg: 'partially applied Data Sync job receipt was not shown',
    });
    expect(await readTargetRows()).toEqual(['1|a', '2|B-new', '3|c']);
    expect(
      psql(fixture.tgtDatabase, `SELECT last_value FROM public.${trigger!.sequenceName}`),
    ).toBe('1');
    const result = await $('[data-testid="data-sync-execute-done"]');
    expect(await result.getText()).toContain('Partially applied');
  });

  it('cancels a running target trigger and verifies that no target rows committed', async () => {
    trigger = await installTrigger('UPDATE', 'NEW.id = 2', 'PERFORM pg_sleep(12);');
    await openReviewedPlan();
    await $('[data-testid="data-sync-start"]').click();
    await $('[data-testid="data-sync-cancel"]').waitForDisplayed({ timeout: 15_000 });
    await waitForAttemptedTrigger(trigger.sequenceName);
    await captureStage('running-cancel');
    await $('[data-testid="data-sync-cancel"]').click();
    await browser.waitUntil(
      async () => {
        const state = await $('[data-testid="data-sync-window"]').getAttribute('data-sync-state');
        const cancelVisible = await $('[data-testid="data-sync-cancel"]')
          .isDisplayed()
          .catch(() => false);
        return state === 'done' && !cancelVisible;
      },
      { timeout: resultTimeout, timeoutMsg: 'cancelled Data Sync did not reach a terminal result' },
    );

    await captureStage('result-cancelled');
    await logResultGeometry('cancelled');
    const result = await $('[data-testid="data-sync-execute-done"]');
    expect(await result.getText()).toContain('Data Sync apply job was cancelled.');
    expect(await readTargetRows()).toEqual(['1|a', '2|b', '3|c']);
    expect(
      psql(fixture!.tgtDatabase, `SELECT last_value FROM public.${trigger!.sequenceName}`),
    ).toBe('1');
  });
});
