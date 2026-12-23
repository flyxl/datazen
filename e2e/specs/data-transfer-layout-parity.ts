import { browser, expect } from '@wdio/globals';
import { execFileSync } from 'node:child_process';
import { invokeBackend, openDataTransferWindow } from '../helpers.js';
import { closeExtraWindows, selectDzOptionInWrap } from '../helpers.js';

type Rect = [number, number, number, number];
type SqlRow = Record<string, string | number | null>;

const STAMP = Date.now().toString(36);
const SOURCE_ID = `transfer_layout_source_${STAMP}`;
const TARGET_ID = `transfer_layout_target_${STAMP}`;
const SOURCE_NAME = `Transfer Layout Source ${STAMP}`;
const TARGET_NAME = `Transfer Layout Target ${STAMP}`;
const SOURCE_DATABASE = process.env.E2E_PG_DB || 'datazen_e2e';
const TARGET_DATABASE = process.env.E2E_PG_SECONDARY_DB || 'datazen_e2e_alt';
const TABLE = `rune_mode_${STAMP}`;

function pgConfig(id: string, name: string, database: string, readOnly: boolean) {
  return {
    id,
    name,
    databaseType: 'postgresql',
    host: process.env.E2E_PG_HOST || '127.0.0.1',
    port: Number(process.env.E2E_PG_PORT) || 5432,
    username: process.env.E2E_PG_USER || 'postgres',
    password: process.env.E2E_PG_PASSWORD || '',
    database,
    sslMode: 'disable',
    readOnly,
  };
}

function independentQuery(database: string, sql: string): string {
  return execFileSync(
    'psql',
    [
      '-X',
      '-qAt',
      '-v',
      'ON_ERROR_STOP=1',
      '-h',
      process.env.E2E_PG_HOST || '127.0.0.1',
      '-p',
      String(Number(process.env.E2E_PG_PORT) || 5432),
      '-U',
      process.env.E2E_PG_USER || 'postgres',
      '-d',
      database,
      '-c',
      sql,
    ],
    {
      encoding: 'utf8',
      env: { ...process.env, PGPASSWORD: process.env.E2E_PG_PASSWORD || '' },
    },
  ).trim();
}

function tableExists(database: string): boolean {
  return (
    independentQuery(
      database,
      `SELECT EXISTS (
       SELECT 1 FROM information_schema.tables
       WHERE table_schema = 'public' AND table_name = '${TABLE}'
     )`,
    ) === 't'
  );
}

function tableColumns(database: string): string[] {
  const output = independentQuery(
    database,
    `SELECT column_name FROM information_schema.columns
     WHERE table_schema = 'public' AND table_name = '${TABLE}' ORDER BY ordinal_position`,
  );
  return output ? output.split('\n') : [];
}

function tableRows(database: string): SqlRow[] {
  const output = independentQuery(
    database,
    `SELECT COALESCE(json_agg(to_jsonb(row_data) ORDER BY id), '[]'::json)::text
     FROM (SELECT * FROM public.${TABLE}) AS row_data`,
  );
  return JSON.parse(output) as SqlRow[];
}

async function readStageGeometry(stage: string, table = TABLE) {
  return browser.execute(
    (activeStage: string, activeTable: string) => {
      const rect = (element: Element | null): number[] | null => {
        if (!element) return null;
        const box = element.getBoundingClientRect();
        return [box.x, box.y, box.width, box.height];
      };
      const byId = (id: string) => document.querySelector(`[data-testid="${id}"]`);
      const root = byId('data-transfer-window');
      const step = byId(`data-transfer-step-${activeStage}`);
      const stepper = step?.closest('div.border-b') ?? null;
      const content = stepper?.nextElementSibling ?? null;
      const navigation = content?.nextElementSibling ?? null;
      const option = (id: string) => byId(id)?.closest('label') ?? null;
      const tableRow =
        Array.from(document.querySelectorAll('[data-testid="data-transfer-table-row"]')).find(
          (row) => row.textContent?.includes(activeTable),
        ) ?? null;
      return {
        viewport: [innerWidth, innerHeight],
        root: rect(root),
        chrome: rect(root?.firstElementChild ?? null),
        stepper: rect(stepper),
        content: rect(content),
        body: rect(content?.firstElementChild ?? null),
        navigation: rect(navigation),
        status: rect(navigation?.nextElementSibling ?? null),
        setupOption: activeStage === 'setup' ? rect(option('data-transfer-mode-data')) : null,
        objectRow: activeStage === 'objects' ? rect(tableRow) : null,
        mapping: activeStage === 'mapping' ? rect(byId('data-transfer-mapping-step')) : null,
        mappingSidebar:
          activeStage === 'mapping'
            ? rect(byId('data-transfer-mapping-step')?.firstElementChild ?? null)
            : null,
        mappingEditor: activeStage === 'mapping' ? rect(byId('data-transfer-column-editor')) : null,
        mappingTargetTitle:
          activeStage === 'mapping'
            ? rect(
                byId('data-transfer-target-table-input')?.closest('label')?.firstElementChild ??
                  null,
              )
            : null,
        mappingTargetLabel:
          activeStage === 'mapping'
            ? rect(byId('data-transfer-target-table-input')?.closest('label') ?? null)
            : null,
        mappingTargetInput:
          activeStage === 'mapping' ? rect(byId('data-transfer-target-table-input')) : null,
        mappingAutoMatch: activeStage === 'mapping' ? rect(byId('data-transfer-auto-match')) : null,
        mappingClearUnmapped:
          activeStage === 'mapping' ? rect(byId('data-transfer-clear-unmapped')) : null,
        mappingWarning:
          activeStage === 'mapping' ? rect(byId('data-transfer-unmapped-target-warning')) : null,
        columnTable: activeStage === 'mapping' ? rect(byId('data-transfer-column-table')) : null,
        columnHeader:
          activeStage === 'mapping'
            ? rect(byId('data-transfer-column-table')?.firstElementChild ?? null)
            : null,
        firstColumnRow: activeStage === 'mapping' ? rect(byId('data-transfer-column-row')) : null,
        preview: activeStage === 'preview' ? rect(byId('data-transfer-preview')) : null,
        previewPlan:
          activeStage === 'preview'
            ? rect(byId('data-transfer-preview')?.firstElementChild ?? null)
            : null,
        previewWarning:
          activeStage === 'preview'
            ? rect(byId('data-transfer-preview')?.lastElementChild ?? null)
            : null,
        execute: activeStage === 'preview' ? rect(byId('data-transfer-execute')) : null,
        result: activeStage === 'result' ? rect(byId('data-transfer-result')) : null,
        resultStatus:
          activeStage === 'result' ? rect(byId('data-transfer-job-verdict-status')) : null,
        resultCancel: activeStage === 'result' ? rect(byId('data-transfer-job-cancel')) : null,
        resultProgress: activeStage === 'result' ? rect(byId('data-transfer-job-progress')) : null,
        resultRows: activeStage === 'result' ? rect(byId('data-transfer-job-rows')) : null,
        resultBoundary:
          activeStage === 'result' ? rect(byId('data-transfer-job-boundary-data')) : null,
      };
    },
    stage,
    table,
  );
}

async function selectOptionByValue(wrapperTestId: string, value: string): Promise<void> {
  await browser.execute((testId: string) => {
    const wrapper = document.querySelector(`[data-testid="${testId}"]`);
    const trigger = wrapper?.querySelector('button[aria-haspopup="listbox"]') as HTMLElement | null;
    if (!trigger) throw new Error(`Select trigger not found in ${testId}`);
    trigger.click();
  }, wrapperTestId);
  await browser.waitUntil(
    () => browser.execute(() => Boolean(document.querySelector('[data-testid="select-listbox"]'))),
    { timeoutMsg: `Select listbox did not open in ${wrapperTestId}` },
  );
  await browser.execute((optionValue: string) => {
    const option = Array.from(document.querySelectorAll('[data-testid="select-option"]')).find(
      (candidate) => candidate.id.endsWith(`-${optionValue}`),
    ) as HTMLElement | undefined;
    if (!option) throw new Error(`Select option value not found: ${optionValue}`);
    option.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true }));
  }, value);
  await browser.pause(200);
}

describe('Data Transfer Native layout parity', () => {
  it('matches the Native Rune endpoints geometry at 1000×720', async () => {
    const settings = await invokeBackend<Record<string, unknown>>('get_host_settings');
    await invokeBackend('save_host_settings', { settings: { ...settings, language: 'en' } });
    await browser.pause(350);
    await openDataTransferWindow();
    await browser.setWindowSize(1000, 720);
    await browser.waitUntil(
      () => browser.execute(() => innerWidth === 1000 && innerHeight === 720),
      { timeoutMsg: 'Data Transfer window did not reach the Native parity viewport' },
    );

    const layout = await browser.execute(() => {
      const rect = (element: Element | null): number[] | null => {
        if (!element) return null;
        const box = element.getBoundingClientRect();
        return [box.x, box.y, box.width, box.height];
      };
      const byId = (id: string) => document.querySelector(`[data-testid="${id}"]`);
      const root = byId('data-transfer-window');
      const step = byId('data-transfer-step-endpoints');
      const stepper = step?.closest('div.border-b') ?? null;
      const content = stepper?.nextElementSibling ?? null;
      const navigation = content?.nextElementSibling ?? null;
      return {
        viewport: [innerWidth, innerHeight],
        root: rect(root),
        chrome: rect(root?.firstElementChild ?? null),
        stepper: rect(stepper),
        content: rect(content),
        navigation: rect(navigation),
        status: rect(navigation?.nextElementSibling ?? null),
        profileName: rect(byId('data-transfer-profile-name')),
        source: rect(byId('data-transfer-source')),
        sourceConnection: rect(byId('data-transfer-source')?.querySelector('button') ?? null),
        target: rect(byId('data-transfer-target')),
        targetConnection: rect(byId('data-transfer-target')?.querySelector('button') ?? null),
        back: rect(navigation?.querySelector('button') ?? null),
        next: rect(byId('data-transfer-next')),
      };
    });

    const assertRect = (name: string, actual: number[] | null, expected: Rect, tolerance = 1) => {
      if (
        !actual ||
        actual.length !== expected.length ||
        actual.some((value, index) => Math.abs(value - expected[index]) > tolerance)
      ) {
        throw new Error(`${name} geometry differs from Native Rune: ${JSON.stringify(actual)}`);
      }
    };

    expect(layout.viewport).toEqual([1000, 720]);
    assertRect('root', layout.root, [0, 0, 1000, 720]);
    assertRect('chrome', layout.chrome, [0, 0, 1000, 40]);
    assertRect('stepper', layout.stepper, [0, 40, 1000, 49]);
    assertRect('content', layout.content, [0, 89, 1000, 530]);
    assertRect('navigation', layout.navigation, [0, 619, 1000, 61]);
    assertRect('status', layout.status, [0, 680, 1000, 40]);
    assertRect('profile name', layout.profileName, [201, 154, 206, 36], 3);
    assertRect('source', layout.source, [213, 314, 275, 56]);
    assertRect('source connection', layout.sourceConnection, [213, 334, 275, 36]);
    assertRect('target', layout.target, [512, 314, 275, 56]);
    assertRect('target connection', layout.targetConnection, [512, 334, 275, 36]);
    assertRect('back button', layout.back, [24, 632, 86.4, 36], 5);
    assertRect('next button', layout.next, [890.9, 632, 85.1, 36], 5);
  });

  it('captures Native/React later-step geometry and applies an isolated PostgreSQL transfer at 1000×720', async () => {
    if (!['127.0.0.1', 'localhost', '::1'].includes(process.env.E2E_PG_HOST || '127.0.0.1')) {
      throw new Error('This destructive layout parity journey requires a loopback PostgreSQL host');
    }
    if (tableExists(SOURCE_DATABASE) || tableExists(TARGET_DATABASE)) {
      throw new Error(`Refusing to overwrite pre-existing isolated layout fixture ${TABLE}`);
    }

    let sourceCreated = false;
    let targetCreated = false;
    let mainWindow: string | undefined;
    try {
      sourceCreated = true;
      independentQuery(
        SOURCE_DATABASE,
        `CREATE TABLE public.${TABLE} (id INTEGER PRIMARY KEY, label TEXT NOT NULL);
         INSERT INTO public.${TABLE} VALUES (1, 'layout-ada'), (2, 'layout-lin')`,
      );
      targetCreated = true;
      independentQuery(
        TARGET_DATABASE,
        `CREATE TABLE public.${TABLE} (
           id INTEGER PRIMARY KEY,
           label TEXT NOT NULL,
           target_marker TEXT NOT NULL DEFAULT 'target-default'
         );
         INSERT INTO public.${TABLE} VALUES (8, 'target-sentinel', 'preserve-before')`,
      );
      expect(tableRows(SOURCE_DATABASE)).toEqual([
        { id: 1, label: 'layout-ada' },
        { id: 2, label: 'layout-lin' },
      ]);
      expect(tableRows(TARGET_DATABASE)).toEqual([
        { id: 8, label: 'target-sentinel', target_marker: 'preserve-before' },
      ]);

      mainWindow = await browser.getWindowHandle();
      for (const [id, name, database, readOnly] of [
        [SOURCE_ID, SOURCE_NAME, SOURCE_DATABASE, true],
        [TARGET_ID, TARGET_NAME, TARGET_DATABASE, false],
      ] as const) {
        await invokeBackend('save_connection', {
          config: pgConfig(id, name, database, readOnly),
        });
      }
      const settings = await invokeBackend<Record<string, unknown>>('get_host_settings');
      await invokeBackend('save_host_settings', { settings: { ...settings, language: 'en' } });
      await browser.pause(350);
      await openDataTransferWindow();
      await browser.setWindowSize(1000, 720);
      await browser.waitUntil(
        () => browser.execute(() => innerWidth === 1000 && innerHeight === 720),
        { timeoutMsg: 'Data Transfer window did not reach the Native parity viewport' },
      );
      await selectDzOptionInWrap('data-transfer-source', SOURCE_NAME);
      await selectDzOptionInWrap('data-transfer-target', TARGET_NAME);

      const layouts: Record<string, Awaited<ReturnType<typeof readStageGeometry>>> = {};
      const assertRect = (name: string, actual: number[] | null, expected: Rect, tolerance = 2) => {
        if (
          !actual ||
          actual.length !== expected.length ||
          actual.some((value, index) => Math.abs(value - expected[index]) > tolerance)
        ) {
          throw new Error(`${name} geometry differs from Native Rune: ${JSON.stringify(actual)}`);
        }
      };
      const assertRectHead = (
        name: string,
        actual: number[] | null,
        expected: [number, number, number],
        tolerance = 2,
      ) => {
        if (
          !actual ||
          actual.length !== 4 ||
          actual
            .slice(0, 3)
            .some((value, index) => Math.abs(value - expected[index]) > tolerance) ||
          actual[3] <= 0
        ) {
          throw new Error(`${name} frame differs from Native Rune: ${JSON.stringify(actual)}`);
        }
      };
      const assertRectTolerances = (
        name: string,
        actual: number[] | null,
        expected: Rect,
        tolerances: Rect,
      ) => {
        if (
          !actual ||
          actual.length !== expected.length ||
          actual.some((value, index) => Math.abs(value - expected[index]) > tolerances[index])
        ) {
          throw new Error(`${name} geometry differs from Native Rune: ${JSON.stringify(actual)}`);
        }
      };
      const assertRightAlignedAction = (name: string, actual: number[] | null) => {
        if (
          !actual ||
          actual.length !== 4 ||
          Math.abs(actual[0] + actual[2] - 976) > 1 ||
          Math.abs(actual[1] - 632) > 1 ||
          Math.abs(actual[3] - 36) > 1
        ) {
          throw new Error(
            `${name} is not aligned with the Native footer: ${JSON.stringify(actual)}`,
          );
        }
      };
      const assertSharedWindowFrame = (stage: string) => {
        const geometry = layouts[stage];
        expect(geometry.viewport).toEqual([1000, 720]);
        assertRect(`${stage} root`, geometry.root, [0, 0, 1000, 720]);
        assertRect(`${stage} chrome`, geometry.chrome, [0, 0, 1000, 40]);
        assertRect(`${stage} stepper`, geometry.stepper, [0, 40, 1000, 49]);
        assertRect(`${stage} content`, geometry.content, [0, 89, 1000, 530]);
        assertRect(`${stage} navigation`, geometry.navigation, [0, 619, 1000, 61]);
        assertRect(`${stage} status`, geometry.status, [0, 680, 1000, 40]);
      };

      await $('[data-testid="data-transfer-step-endpoints"]').waitForDisplayed();
      await $('[data-testid="data-transfer-next"]').waitForClickable({ timeout: 15000 });
      await $('[data-testid="data-transfer-next"]').click();
      await $('[data-testid="data-transfer-step-setup"]').waitForDisplayed();
      layouts.setup = await readStageGeometry('setup');
      console.log(`Data Transfer layout setup: ${JSON.stringify(layouts.setup)}`);
      assertSharedWindowFrame('setup');
      assertRect('setup data mode', layouts.setup.setupOption, [208.5, 170, 574, 66], 4.5);

      await $('[data-testid="data-transfer-mode-data"]').click();
      await selectOptionByValue('data-transfer-write-mode', 'truncateInsert');
      const destructiveConfirmation = await $('[data-testid="data-transfer-destructive-confirm"]');
      if (!(await destructiveConfirmation.isSelected())) await destructiveConfirmation.click();
      console.log(
        `Data Transfer mode selection: ${JSON.stringify({
          mode: await $('[data-testid="data-transfer-write-mode"]').getText(),
          destructiveConfirmed: await destructiveConfirmation.isSelected(),
        })}`,
      );

      await $('[data-testid="data-transfer-next"]').click();
      await browser.waitUntil(
        () =>
          browser.execute(
            () => document.querySelectorAll('[data-testid="data-transfer-table-row"]').length > 0,
          ),
        {
          timeout: 30000,
          timeoutMsg: 'Data Transfer objects did not load from isolated PostgreSQL',
        },
      );
      const selection = await browser.execute((fixtureTable: string) => {
        const rows = Array.from(
          document.querySelectorAll('[data-testid="data-transfer-table-row"]'),
        );
        let matched = 0;
        for (const row of rows) {
          const checkbox = row.querySelector('input[type="checkbox"]') as HTMLInputElement | null;
          if (!checkbox) continue;
          const shouldSelect = row.textContent?.includes(fixtureTable) ?? false;
          if (shouldSelect) matched += 1;
          if (checkbox.checked !== shouldSelect) checkbox.click();
        }
        return {
          matched,
          selected: rows.filter((row) => {
            const checkbox = row.querySelector('input[type="checkbox"]') as HTMLInputElement | null;
            return checkbox?.checked ?? false;
          }).length,
        };
      }, TABLE);
      expect(selection).toEqual({ matched: 1, selected: 1 });
      layouts.objects = await readStageGeometry('objects');
      console.log(`Data Transfer layout objects: ${JSON.stringify(layouts.objects)}`);
      assertSharedWindowFrame('objects');
      assertRect('objects fixture row', layouts.objects.objectRow, [25, 158, 950, 36], 2);

      await $('[data-testid="data-transfer-next"]').waitForClickable({ timeout: 15000 });
      await $('[data-testid="data-transfer-next"]').click();
      await $('[data-testid="data-transfer-mapping-step"]').waitForDisplayed({ timeout: 30000 });
      await $('[data-testid="data-transfer-column-row"]').waitForDisplayed({ timeout: 30000 });
      layouts.mapping = await readStageGeometry('mapping');
      console.log(`Data Transfer layout mapping: ${JSON.stringify(layouts.mapping)}`);
      assertSharedWindowFrame('mapping');
      assertRectTolerances(
        'mapping panel',
        layouts.mapping.mapping,
        [24, 121, 952, 466],
        [2, 2, 1, 3],
      );
      assertRectTolerances(
        'mapping sidebar',
        layouts.mapping.mappingSidebar,
        [24, 121, 224, 466],
        [2, 2, 2, 3],
      );
      assertRectTolerances(
        'mapping editor',
        layouts.mapping.mappingEditor,
        [264, 121, 712, 466],
        [2, 2, 1, 3],
      );
      assertRectTolerances(
        'mapping target label',
        layouts.mapping.mappingTargetTitle,
        [264, 121, 712, 15],
        [2, 2, 1, 2],
      );
      assertRectTolerances(
        'mapping target input',
        layouts.mapping.mappingTargetInput,
        [264, 141, 712, 38],
        [2, 2, 1, 2],
      );
      assertRectTolerances(
        'mapping auto-match action',
        layouts.mapping.mappingAutoMatch,
        [264, 191, 139.3, 20],
        [2, 2, 2, 2],
      );
      assertRectTolerances(
        'mapping clear-unmapped action',
        layouts.mapping.mappingClearUnmapped,
        [411.3, 191, 112.9, 20],
        [2, 2, 2, 2],
      );
      assertRectTolerances(
        'mapping unmapped warning',
        layouts.mapping.mappingWarning,
        [264, 223, 712, 18],
        [2, 2, 1, 2],
      );
      assertRectTolerances(
        'mapping column table',
        layouts.mapping.columnTable,
        [264, 253, 712, 122],
        [2, 2, 1, 8],
      );

      await $('[data-testid="data-transfer-next"]').waitForClickable({ timeout: 15000 });
      await $('[data-testid="data-transfer-next"]').click();
      await $('[data-testid="data-transfer-preview"]').waitForDisplayed({ timeout: 90000 });
      layouts.preview = await readStageGeometry('preview');
      console.log(`Data Transfer layout preview: ${JSON.stringify(layouts.preview)}`);
      assertSharedWindowFrame('preview');
      assertRectTolerances(
        'preview panel',
        layouts.preview.preview,
        [24, 121, 952, 94],
        [2, 2, 1, 3],
      );
      assertRightAlignedAction('preview execute button', layouts.preview.execute);
      const previewText = await $('[data-testid="data-transfer-preview"]').getText();
      console.log(`Data Transfer preview contents: ${previewText}`);
      expect(previewText).toContain(TABLE);
      expect(previewText).toContain('(truncateInsert)');
      expect(
        await browser.execute(
          () =>
            document.querySelectorAll(
              '[data-testid^="data-transfer-ddl-preview-"], [data-testid^="data-transfer-ddl-editor-"]',
            ).length,
        ),
      ).toBe(0);
      expect(tableRows(SOURCE_DATABASE)).toEqual([
        { id: 1, label: 'layout-ada' },
        { id: 2, label: 'layout-lin' },
      ]);
      expect(tableRows(TARGET_DATABASE)).toEqual([
        { id: 8, label: 'target-sentinel', target_marker: 'preserve-before' },
      ]);

      const execute = await $('[data-testid="data-transfer-execute"]');
      await execute.waitForClickable({ timeout: 15000 });
      await execute.click();
      await $('[data-testid="data-transfer-execute-confirm-dialog"]').waitForDisplayed({
        timeout: 15000,
      });
      expect(await $('[data-testid="data-transfer-execute-confirm"]').getText()).toContain(TABLE);
      await $('[data-testid="data-transfer-execute-confirm-proceed"]').click();
      await $('[data-testid="data-transfer-result"]').waitForDisplayed({ timeout: 90000 });
      await browser.waitUntil(
        async () =>
          (await $('[data-testid="data-transfer-result"]').getAttribute(
            'data-verdict-severity',
          )) !== 'active',
        {
          timeout: 90000,
          timeoutMsg: 'Isolated PostgreSQL Data Transfer did not reach a terminal result',
        },
      );
      layouts.result = await readStageGeometry('result');
      console.log(`Data Transfer layout result: ${JSON.stringify(layouts.result)}`);
      console.log(`Data Transfer full wizard geometry: ${JSON.stringify(layouts)}`);
      const resultPanel = await $('[data-testid="data-transfer-result"]');
      console.log(
        `Data Transfer result receipt: ${JSON.stringify({
          severity: await resultPanel.getAttribute('data-verdict-severity'),
          completed: await resultPanel.getAttribute('data-completed'),
          text: await resultPanel.getText(),
        })}`,
      );

      expect(layouts.setup.viewport).toEqual([1000, 720]);
      expect(layouts.objects.objectRow).not.toBeNull();
      expect(layouts.mapping.mapping).not.toBeNull();
      expect(layouts.preview.preview).not.toBeNull();
      expect(layouts.result.result).not.toBeNull();
      assertSharedWindowFrame('result');
      assertRectTolerances(
        'result card',
        layouts.result.result,
        [188, 121, 624, 216],
        [2, 2, 1, 3],
      );
      console.log(`Data Transfer completed all steps: ${JSON.stringify(layouts)}`);
      expect(await resultPanel.getAttribute('data-verdict-severity')).toBe('ok');
      expect(await resultPanel.getAttribute('data-completed')).toBe('true');
      expect(tableColumns(TARGET_DATABASE)).toEqual(['id', 'label', 'target_marker']);
      expect(tableRows(TARGET_DATABASE)).toEqual([
        { id: 1, label: 'layout-ada', target_marker: 'target-default' },
        { id: 2, label: 'layout-lin', target_marker: 'target-default' },
      ]);
      expect(tableColumns(SOURCE_DATABASE)).toEqual(['id', 'label']);
      expect(tableRows(SOURCE_DATABASE)).toEqual([
        { id: 1, label: 'layout-ada' },
        { id: 2, label: 'layout-lin' },
      ]);
      expect(independentQuery(TARGET_DATABASE, `SELECT count(*) FROM public.${TABLE}`)).toBe('2');
    } finally {
      if (mainWindow) {
        await closeExtraWindows(mainWindow).catch(() => undefined);
        await browser.switchToWindow(mainWindow).catch(() => undefined);
      }
      await invokeBackend('delete_connection', { id: SOURCE_ID }).catch(() => undefined);
      await invokeBackend('delete_connection', { id: TARGET_ID }).catch(() => undefined);
      if (targetCreated) independentQuery(TARGET_DATABASE, `DROP TABLE IF EXISTS public.${TABLE}`);
      if (sourceCreated) independentQuery(SOURCE_DATABASE, `DROP TABLE IF EXISTS public.${TABLE}`);
    }
  });
});
