import { browser, expect } from '@wdio/globals';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { createRequire } from 'node:module';
import {
  advanceSchemaDiffToReview,
  clickSchemaDiffCompare,
  clickSchemaDiffGeneratePlan,
  closeExtraWindows,
  disconnectBackend,
  invokeBackend,
  openSchemaDiffWindow,
  selectSchemaDiffEndpoints,
  setSchemaDiffTables,
} from '../helpers.js';

type Rect = [number, number, number, number];
type SqliteFile = {
  exec(sql: string): void;
  prepare(sql: string): {
    all(): Array<Record<string, unknown>>;
    get(): Record<string, unknown> | undefined;
  };
  close(): void;
};

const Sqlite = createRequire(import.meta.url)('better-sqlite3') as new (file: string) => SqliteFile;

async function deployAndWaitForResult() {
  const deploy = await $('[data-testid="schema-diff-deploy"]');
  await deploy.waitForClickable({ timeout: 15000 });
  await deploy.click();
  await $('[data-testid="schema-diff-deploy-result"]').waitForDisplayed({ timeout: 90000 });
}

async function readDeployGeometry() {
  return browser.execute(() => {
    const rect = (element: Element | null): number[] | null => {
      if (!element) return null;
      const box = element.getBoundingClientRect();
      return [box.x, box.y, box.width, box.height];
    };
    const byId = (id: string) => document.querySelector(`[data-testid="${id}"]`);
    const root = byId('schema-diff-window');
    const step = byId('schema-diff-step-deploy');
    const stepper = step?.closest('div.border-b') ?? null;
    const job = byId('schema-diff-job-status');
    const content = job?.nextElementSibling ?? stepper?.nextElementSibling ?? null;
    const navigation = content?.nextElementSibling ?? null;
    const option = (id: string) => byId(id)?.parentElement ?? null;
    return {
      viewport: [innerWidth, innerHeight],
      root: rect(root),
      chrome: rect(root?.firstElementChild ?? null),
      stepper: rect(stepper),
      job: rect(job),
      content: rect(content),
      panel: rect(byId('schema-diff-right-panel')),
      transaction: rect(option('schema-diff-use-transaction')),
      rollback: rect(option('schema-diff-require-rollback')),
      result: rect(byId('schema-diff-deploy-result')),
      navigation: rect(navigation),
      status: rect(navigation?.nextElementSibling ?? null),
      back: rect(navigation?.querySelector('button') ?? null),
      deploy: rect(navigation?.querySelector('[data-testid="schema-diff-deploy"]') ?? null),
    };
  });
}

async function readIntermediateGeometry(stage: 'objects' | 'compare' | 'plan', table: string) {
  return browser.execute(
    (activeStage: string, activeTable: string) => {
      const rect = (element: Element | null): number[] | null => {
        if (!element) return null;
        const box = element.getBoundingClientRect();
        return [box.x, box.y, box.width, box.height];
      };
      const byId = (id: string) => document.querySelector(`[data-testid="${id}"]`);
      const labelTextRect = (id: string): number[] | null => {
        const label = byId(id)?.closest('label');
        const textNode = Array.from(label?.childNodes ?? []).find(
          (node) => node.nodeType === Node.TEXT_NODE && node.textContent?.trim(),
        );
        if (!textNode) return null;
        const range = document.createRange();
        range.selectNodeContents(textNode);
        const box = range.getBoundingClientRect();
        return [box.x, box.y, box.width, box.height];
      };
      const root = byId('schema-diff-window');
      const step = byId(`schema-diff-step-${activeStage}`);
      const stepper = step?.closest('div.border-b') ?? null;
      const job = byId('schema-diff-job-status');
      const content = job?.nextElementSibling ?? stepper?.nextElementSibling ?? null;
      const navigation = content?.nextElementSibling ?? null;
      const row =
        Array.from(document.querySelectorAll('[data-testid="schema-diff-table-row"]')).find(
          (element) => element.getAttribute('data-table-name') === activeTable,
        ) ?? null;
      const detail = byId('schema-diff-detail-panel');
      const rightPanel = byId('schema-diff-right-panel');
      const planPanel = byId('schema-diff-plan-panel');
      const planRoot = planPanel?.firstElementChild ?? null;
      const planStatements = planRoot?.querySelector('.max-h-64') ?? null;
      const allowDestructive = byId('schema-diff-allow-destructive');
      const includeIndexes = byId('schema-diff-include-indexes');
      return {
        viewport: [innerWidth, innerHeight],
        root: rect(root),
        chrome: rect(root?.firstElementChild ?? null),
        stepper: rect(stepper),
        job: rect(job),
        content: rect(content),
        body: rect(content?.firstElementChild ?? null),
        navigation: rect(navigation),
        status: rect(navigation?.nextElementSibling ?? null),
        objectsStep: activeStage === 'objects' ? rect(byId('schema-diff-objects-step')) : null,
        objectsPanel: activeStage === 'objects' ? rect(byId('schema-diff-objects-panel')) : null,
        objectsRow: activeStage === 'objects' ? rect(row) : null,
        unifiedPicker:
          activeStage === 'objects' ? rect(byId('schema-diff-unified-object-picker')) : null,
        compareRow: activeStage === 'compare' ? rect(detail?.parentElement ?? null) : null,
        tableList: activeStage === 'compare' ? rect(byId('schema-diff-table-list')) : null,
        tableListHeader:
          activeStage === 'compare'
            ? rect(byId('schema-diff-table-list')?.firstElementChild ?? null)
            : null,
        compareTableRow:
          activeStage === 'compare' ? rect(byId(`schema-diff-table-row-${activeTable}`)) : null,
        detailPanel: activeStage === 'compare' ? rect(detail) : null,
        planStep: activeStage === 'plan' ? rect(rightPanel?.parentElement ?? null) : null,
        planActions:
          activeStage === 'plan' ? rect(rightPanel?.previousElementSibling ?? null) : null,
        planActionItems:
          activeStage === 'plan'
            ? Object.fromEntries(
                [
                  'schema-diff-copy-sql',
                  'schema-diff-profile-select',
                  'schema-diff-profile-load',
                  'schema-diff-profile-save',
                  'schema-diff-profile-delete',
                  'schema-diff-export-config',
                  'schema-diff-import-config',
                ].map((id) => [id, rect(byId(id))]),
              )
            : null,
        rightPanel: activeStage === 'plan' ? rect(rightPanel) : null,
        planPanel: activeStage === 'plan' ? rect(planPanel) : null,
        planRegenerate: activeStage === 'plan' ? rect(byId('schema-diff-regenerate-plan')) : null,
        planBody: activeStage === 'plan' ? rect(planPanel?.firstElementChild ?? null) : null,
        planOptions:
          activeStage === 'plan'
            ? rect(planPanel?.firstElementChild?.firstElementChild ?? null)
            : null,
        planContentItems:
          activeStage === 'plan'
            ? Array.from(planRoot?.children ?? []).map((element) => ({
                testId: element.getAttribute('data-testid'),
                className: element.getAttribute('class'),
                rect: rect(element),
                text: element.textContent?.trim().slice(0, 120) ?? '',
              }))
            : null,
        planStatementItems:
          activeStage === 'plan'
            ? Array.from(planStatements?.children ?? []).map((element) => ({
                rect: rect(element),
                children: Array.from(element.children).map((child) => ({
                  className: child.getAttribute('class'),
                  rect: rect(child),
                  text: child.textContent?.trim().slice(0, 120) ?? '',
                })),
              }))
            : null,
        allowDestructive:
          activeStage === 'plan' ? rect(allowDestructive?.closest('label') ?? null) : null,
        allowDestructiveInput: activeStage === 'plan' ? rect(allowDestructive) : null,
        allowDestructiveText:
          activeStage === 'plan' ? labelTextRect('schema-diff-allow-destructive') : null,
        includeIndexes:
          activeStage === 'plan' ? rect(includeIndexes?.closest('label') ?? null) : null,
        includeIndexesInput: activeStage === 'plan' ? rect(includeIndexes) : null,
        includeIndexesText:
          activeStage === 'plan' ? labelTextRect('schema-diff-include-indexes') : null,
        planRollbackStatus:
          activeStage === 'plan' ? rect(byId('schema-diff-rollback-status')) : null,
      };
    },
    stage,
    table,
  );
}

function assertDeployGeometry(
  layout: Awaited<ReturnType<typeof readDeployGeometry>>,
  phase: 'before' | 'rolled_back' | 'committed',
) {
  const assertRect = (name: string, actual: number[] | null, expected: Rect, tolerance = 1) => {
    if (
      !actual ||
      actual.length !== expected.length ||
      actual.some((value, index) => Math.abs(value - expected[index]) > tolerance)
    ) {
      throw new Error(`${name} geometry differs from Native Rune: ${JSON.stringify(actual)}`);
    }
  };
  const completed = phase !== 'before';
  const content: Rect = completed ? [0, 164, 900, 375] : [0, 130, 900, 409];
  const panelY = completed ? 188 : 154;
  expect(layout.viewport).toEqual([900, 640]);
  assertRect('root', layout.root, [0, 0, 900, 640]);
  assertRect('chrome', layout.chrome, [0, 0, 900, 40]);
  assertRect('stepper', layout.stepper, [0, 40, 900, 49]);
  assertRect('job status', layout.job, completed ? [0, 89, 900, 75] : [0, 89, 900, 41], 1);
  assertRect('content', layout.content, content, completed ? 2 : 1);
  assertRect('navigation', layout.navigation, [0, 539, 900, 61]);
  assertRect('status bar', layout.status, [0, 600, 900, 40]);
  assertRect('deploy panel', layout.panel, [133.5, panelY, 624, 362], 5);
  assertRect('Back button', layout.back, [24, 552, 86.4, 36], 5);
  // Native and WebKit text metrics differ slightly; the bottom CTA right edge stays aligned.
  assertRect('Deploy button', layout.deploy, [744.8, 552, 131.3, 36], 8);

  if (completed) {
    assertRect('transaction option', layout.transaction, [150.5, 291, 590, 18], 5);
    assertRect('rollback option', layout.rollback, [150.5, 321, 590, 18], 5);
    assertRect(
      `${phase} result`,
      layout.result,
      phase === 'rolled_back' ? [150.5, 351, 590, 78] : [150.5, 351, 590, 60],
      5,
    );
  } else {
    assertRect('transaction option', layout.transaction, [150.5, 257, 590, 18], 5);
    assertRect('rollback option', layout.rollback, [150.5, 287, 590, 18], 5);
    expect(layout.result).toBeNull();
  }
}

describe('Schema Diff Native layout parity', () => {
  const stamp = Date.now().toString(36);
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'datazen-schema-layout-'));
  const sourceFile = path.join(directory, 'source.sqlite');
  const targetFile = path.join(directory, 'target.sqlite');
  const sourceId = `schema_layout_source_${stamp}`;
  const targetId = `schema_layout_target_${stamp}`;
  const sourceName = `Schema Layout Source ${stamp}`;
  const targetName = `Schema Layout Target ${stamp}`;
  const rollbackTable = `rollback_${stamp}`;
  let mainWindow: string;

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    const source = new Sqlite(sourceFile);
    const target = new Sqlite(targetFile);
    try {
      source.exec(`CREATE TABLE ${rollbackTable} (id INTEGER PRIMARY KEY, label TEXT, note TEXT)`);
      source.exec(`CREATE UNIQUE INDEX ${rollbackTable}_label_unique ON ${rollbackTable}(label)`);
      source.exec(`INSERT INTO ${rollbackTable} (id, label, note) VALUES (3, 'source', 'example')`);
      target.exec(`CREATE TABLE ${rollbackTable} (id INTEGER PRIMARY KEY, label TEXT)`);
      target.exec(`INSERT INTO ${rollbackTable} (id, label) VALUES (1, 'keep'), (2, 'keep')`);
    } finally {
      source.close();
      target.close();
    }

    for (const [id, name, file] of [
      [sourceId, sourceName, sourceFile],
      [targetId, targetName, targetFile],
    ]) {
      await invokeBackend('save_connection', {
        config: {
          id,
          name,
          databaseType: 'sqlite',
          host: '',
          port: 0,
          username: '',
          password: '',
          database: file,
          group: 'E2E',
          sslMode: 'disable',
        },
      });
    }
    for (const connectionId of [sourceId, targetId]) {
      const sessionId = await invokeBackend<string>('connect', { connectionId });
      await disconnectBackend(sessionId);
    }
  });

  after(async () => {
    await closeExtraWindows(mainWindow);
    await browser.switchToWindow(mainWindow);
    await invokeBackend('delete_connection', { id: sourceId }).catch(() => undefined);
    await invokeBackend('delete_connection', { id: targetId }).catch(() => undefined);
    fs.rmSync(directory, { recursive: true, force: true });
  });

  it('matches Native Rune geometry through rollback and regenerated commit at 900×640', async () => {
    const settings = await invokeBackend<Record<string, unknown>>('get_host_settings');
    await invokeBackend('save_host_settings', { settings: { ...settings, language: 'en' } });
    await browser.pause(350);
    await openSchemaDiffWindow();
    await browser.setWindowSize(900, 640);
    await browser.waitUntil(
      () => browser.execute(() => innerWidth === 900 && innerHeight === 640),
      { timeoutMsg: 'Schema Diff window did not reach the Native parity viewport' },
    );

    const layout = await browser.execute(() => {
      const rect = (element: Element | null): number[] | null => {
        if (!element) return null;
        const box = element.getBoundingClientRect();
        return [box.x, box.y, box.width, box.height];
      };
      const byId = (id: string) => document.querySelector(`[data-testid="${id}"]`);
      const root = byId('schema-diff-window');
      const step = byId('schema-diff-step-endpoints');
      const stepper = step?.closest('div.border-b') ?? null;
      const content = stepper?.nextElementSibling ?? null;
      const navigation = content?.nextElementSibling ?? null;
      const source = byId('schema-diff-source');
      const target = byId('schema-diff-target');
      return {
        viewport: [innerWidth, innerHeight],
        root: rect(root),
        chrome: rect(root?.firstElementChild ?? null),
        stepper: rect(stepper),
        content: rect(content),
        navigation: rect(navigation),
        status: rect(navigation?.nextElementSibling ?? null),
        source: rect(source),
        sourceConnection: rect(source?.querySelector('button') ?? null),
        sourceDatabase: rect(byId('schema-diff-source-database')),
        target: rect(target),
        targetConnection: rect(target?.querySelector('button') ?? null),
        targetDatabase: rect(byId('schema-diff-target-database')),
        back: rect(navigation?.querySelector('button') ?? null),
        next: rect(byId('schema-diff-next')),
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

    expect(layout.viewport).toEqual([900, 640]);
    assertRect('root', layout.root, [0, 0, 900, 640]);
    assertRect('chrome', layout.chrome, [0, 0, 900, 40]);
    assertRect('stepper', layout.stepper, [0, 40, 900, 49]);
    assertRect('content', layout.content, [0, 89, 900, 450]);
    assertRect('navigation', layout.navigation, [0, 539, 900, 61]);
    assertRect('status', layout.status, [0, 600, 900, 40]);
    assertRect('source', layout.source, [163, 138, 275, 100]);
    assertRect('source connection', layout.sourceConnection, [163, 158, 275, 36]);
    assertRect('source database', layout.sourceDatabase, [163, 202, 275, 36]);
    assertRect('target', layout.target, [462, 138, 275, 100]);
    assertRect('target connection', layout.targetConnection, [462, 158, 275, 36]);
    assertRect('target database', layout.targetDatabase, [462, 202, 275, 36]);
    assertRect('back button', layout.back, [24, 552, 86.4, 36], 5);
    assertRect('next button', layout.next, [790.9, 552, 85.1, 36], 5);

    await selectSchemaDiffEndpoints(sourceName, targetName);
    await setSchemaDiffTables(rollbackTable);
    const objectsGeometry = await readIntermediateGeometry('objects', rollbackTable);
    console.log(`Schema Diff layout objects: ${JSON.stringify(objectsGeometry)}`);
    assertRect('objects step', objectsGeometry.objectsStep, [138, 113, 624, 402], 1);
    assertRect('objects panel', objectsGeometry.objectsPanel, [138, 113, 624, 64], 2);
    assertRect('objects row', objectsGeometry.objectsRow, [138, 145, 624, 32], 2);
    assertRect('unified object picker', objectsGeometry.unifiedPicker, [138, 189, 624, 191], 3);
    await clickSchemaDiffCompare();
    const compareGeometry = await readIntermediateGeometry('compare', rollbackTable);
    console.log(`Schema Diff layout compare: ${JSON.stringify(compareGeometry)}`);
    assertRect('compare row', compareGeometry.compareRow, [24, 113, 852, 402]);
    assertRect('table list', compareGeometry.tableList, [25, 114, 200, 400]);
    assertRect('table list header', compareGeometry.tableListHeader, [25, 114, 200, 32.5], 1);
    assertRect('selected table row', compareGeometry.compareTableRow, [25, 146.5, 200, 34], 1);
    assertRect('detail panel', compareGeometry.detailPanel, [229, 114, 646, 400]);
    await clickSchemaDiffGeneratePlan();
    const planGeometry = await readIntermediateGeometry('plan', rollbackTable);
    console.log(`Schema Diff layout plan: ${JSON.stringify(planGeometry)}`);
    assertRect('plan step', planGeometry.planStep, [24, 154, 852, 361]);
    assertRect('plan actions', planGeometry.planActions, [24, 154, 852, 80]);
    assertRect('plan right panel', planGeometry.rightPanel, [24, 246, 852, 269]);
    assertRect('plan content', planGeometry.planBody, [41, 264, 818, 208], 2);
    assertRect('plan options', planGeometry.planOptions, [41, 264, 818, 20]);
    assertRect('allow destructive option', planGeometry.allowDestructive, [41, 264, 319, 20], 3);
    assertRect('include indexes option', planGeometry.includeIndexes, [376, 264, 121.4, 20], 3);
    assertRect('regenerate plan control', planGeometry.planRegenerate, [513.4, 264, 73.7, 20], 3);
    assertRect('plan rollback status', planGeometry.planRollbackStatus, [41, 452, 818, 20], 2);
    await advanceSchemaDiffToReview();

    let deployGeometry = await readDeployGeometry();
    assertDeployGeometry(deployGeometry, 'before');

    const confirm = await $('[data-testid="schema-diff-deploy-panel"] input[placeholder="DEPLOY"]');
    if (await confirm.isExisting()) await confirm.setValue('DEPLOY');
    await deployAndWaitForResult();
    expect(
      (await $('[data-testid="schema-diff-deploy-status"]').getText()).toLowerCase(),
    ).toContain('rolled_back');
    expect(await $('[data-testid="schema-diff-deploy-count"]').getText()).toMatch(/^0\s*\/\s*2\b/);
    expect(await $('[data-testid="schema-diff-deploy-errors"]').getText()).not.toBe('');

    const rolledBackTarget = new Sqlite(targetFile);
    try {
      expect(
        rolledBackTarget
          .prepare(`PRAGMA table_info("${rollbackTable}")`)
          .all()
          .map((row) => row.name),
      ).toEqual(['id', 'label']);
      expect(rolledBackTarget.prepare(`SELECT * FROM ${rollbackTable} ORDER BY id`).all()).toEqual([
        { id: 1, label: 'keep' },
        { id: 2, label: 'keep' },
      ]);
      expect(rolledBackTarget.prepare(`PRAGMA index_list("${rollbackTable}")`).all()).toEqual([]);
    } finally {
      rolledBackTarget.close();
    }
    deployGeometry = await readDeployGeometry();
    assertDeployGeometry(deployGeometry, 'rolled_back');

    const back = await $('[data-testid="schema-diff-back"]');
    await back.click();
    const includeIndexes = await $('[data-testid="schema-diff-include-indexes"]');
    if (await includeIndexes.isSelected()) await includeIndexes.click();
    await $('[data-testid="schema-diff-regenerate-plan"]').click();
    await browser.waitUntil(
      () =>
        browser.execute(() => !document.querySelector('[data-testid="schema-diff-deploy-result"]')),
      { timeoutMsg: 'Schema Diff did not clear the previous rollback result before regeneration' },
    );
    await advanceSchemaDiffToReview();
    const retryConfirm = await $(
      '[data-testid="schema-diff-deploy-panel"] input[placeholder="DEPLOY"]',
    );
    if (await retryConfirm.isExisting()) await retryConfirm.setValue('DEPLOY');
    await deployAndWaitForResult();
    expect(
      (await $('[data-testid="schema-diff-deploy-status"]').getText()).toLowerCase(),
    ).toContain('committed');

    const committedTarget = new Sqlite(targetFile);
    try {
      expect(
        committedTarget
          .prepare(`PRAGMA table_info("${rollbackTable}")`)
          .all()
          .map((row) => row.name),
      ).toEqual(['id', 'label', 'note']);
      expect(committedTarget.prepare(`SELECT * FROM ${rollbackTable} ORDER BY id`).all()).toEqual([
        { id: 1, label: 'keep', note: null },
        { id: 2, label: 'keep', note: null },
      ]);
      expect(committedTarget.prepare(`PRAGMA index_list("${rollbackTable}")`).all()).toEqual([]);
    } finally {
      committedTarget.close();
    }
    deployGeometry = await readDeployGeometry();
    assertDeployGeometry(deployGeometry, 'committed');
  });
});
